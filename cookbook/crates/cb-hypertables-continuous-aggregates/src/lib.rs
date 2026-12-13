//! RECIPE 862 (database): TimescaleDB-style hypertables: time/space chunking, chunk exclusion, columnar chunk compression, retention, continuous aggregates, gapfill.
//! LEVEL: advanced
//! Use in: understanding how a relational engine is turned into a time-series store by partitioning on time and pre-aggregating.   Run: cargo run --release -p cb-hypertables-continuous-aggregates
//! COMMON USES: TimescaleDB hypertables and continuous aggregates; the same ideas appear in PostgreSQL declarative partitioning with pg_partman,
//! ClickHouse materialized views over MergeTree partitions, Druid/Pinot segment pruning and rollups, and BigQuery/Snowflake partition pruning.
//! Course: CMU 15-445 (partitioning, materialized views), CMU Database Group time-series talks (TimescaleDB).
//!
//! WHAT: a HYPERTABLE looks like one table `(ts, device, value)` but is stored as many CHUNKS keyed by (time slot, space partition). Queries with a
//! time (or device) predicate only touch chunks whose range can match: CHUNK EXCLUSION. Old chunks are cheap to drop as a whole (RETENTION)
//! and cheap to store if converted to compressed columnar SEGMENTS. A CONTINUOUS AGGREGATE (cagg) keeps a materialised rollup per
//! (time_bucket, device) so dashboards do not rescan raw data.
//! HOW:
//! * CHUNKS: slot = ts.div_euclid(interval); space = hash(device) % S. `scan(lo, hi, device)` uses a BTreeMap range over (slot, space) so
//!   excluded chunks are never even visited; with a device equality predicate the space dimension prunes too.
//! * COMPRESSION: a chunk older than the policy age becomes SEGMENTS: rows grouped by the SEGMENT-BY column (device), sorted by the ORDER-BY column
//!   (ts), each segment holding delta+varint timestamps, XOR+varint values and min/max metadata that lets a query skip it without decoding.
//!   Late inserts into a compressed chunk land in an uncompressed staging area (as in TimescaleDB); the next policy run recompresses it.
//!   Deleting from compressed data first decompresses the chunk.
//! * RETENTION: `drop_chunks(cutoff)` removes whole chunks with end <= cutoff (partial chunks stay: the guarantee is chunk-granular), advances a
//!   floor (older inserts are rejected) and FIRST refreshes caggs up to that floor, so the rollup keeps the history the raw data loses.
//! * CAGG: `mat[(bucket, device)] -> (count, sum, min, max, last)` for buckets below a WATERMARK. Any write below the watermark appends its time range to
//!   an INVALIDATION LOG (inserts at or above it are the tail, found by the real-time part). `refresh(end)` re-materialises invalidated buckets from raw
//!   data and extends the watermark. `RealTime` read = materialised part UNION raw tail aggregated on the fly (TimescaleDB's default); it is stale
//!   only in buckets with pending invalidations. `Fresh` read additionally recomputes those buckets.
//! * GAPFILL: `time_bucket_gapfill` semantics over sparse bucket values: NULL, zero, LOCF (last observation carried forward, may come from before
//!   the window) and linear interpolation between the neighbours on both sides.
//! TESTS: 2000 random insert / late arrival / delete / compress / retention / refresh / query sequences compared with a brute-force oracle that keeps
//! all rows and recomputes every aggregate; plus 3000 random sparse series checking gapfill against an O(n*m) scan. Pruning statistics are printed.
//!
//! Read: TimescaleDB docs, hypertables  https://docs.timescale.com/use-timescale/latest/hypertables/
//! Read: TimescaleDB docs, continuous aggregates  https://docs.timescale.com/use-timescale/latest/continuous-aggregates/
//! Read: Freedman et al., "Timescale: SQL made scalable for time-series data" (TimescaleDB design paper; cited by title, link not checked)
//!
//! TRY NEXT:
//!   - [S] Change `time_bucket` to take an origin (like `time_bucket(width, ts, origin)`) and fix the one place the oracle and the engine must agree on it.
//!     Predict which test breaks first if only the engine uses the origin.
//!   - [S] In `drop_chunks`, remove the "refresh before drop" step. Which assertion in `run_workload` fails and what exactly is lost from the rollup?
//!   - [M] Add a `Fill::Previous` variant to `gapfill` that, unlike LOCF, never crosses a gap longer than N buckets; extend `gapfill_oracle` and the random test.
//!   - [M] The invalidation log is unbounded under heavy late data. Coalesce ranges on insert (keep it sorted and merged) and measure how many ranges the
//!     workload keeps pending at its peak before and after.
//!   - [A] PROJECT: drive this hypertable from the `tsm_time_series_engine` write path (WAL, crash recovery) so chunks and the invalidation log survive a crash, then
//!     compare chunk-exclusion pruning with that recipe's block pruning on the same data.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: rows (rows, buckets, aggregates), segment (the compressed form of a chunk),
// hypertable (chunks, exclusion, compression, retention), cagg (the continuous aggregate), db (the facade that keeps
// them in step) and gapfill. Each one uses only the modules before it.
mod cagg; // watermark, invalidation log, refresh, RealTime and Fresh reads
mod db; // inserts, deletes, refresh and retention that keep the rollups right
mod gapfill; // NULL, zero, LOCF and linear fill over sparse buckets
mod hypertable; // chunks by (time slot, space partition), exclusion, compression, retention
mod rows; // Row, time_bucket, AggRow
mod segment; // segment-by device, order-by ts: delta, XOR and varint columns

pub mod checks;
