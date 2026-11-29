//! RECIPE 861 (database): a TSM/Prometheus-TSDB-style time-series engine: tag index with postings, WAL + head, immutable blocks, compaction, retention, tombstones, downsampling queries.
//! LEVEL: advanced
//! Use in: understanding how InfluxDB (TSM), Prometheus (TSDB) and VictoriaMetrics-like engines ingest, index, compact and query metrics.   Run: cargo run --release -p cb-tsm-time-series-engine
//! COMMON USES: metrics backends (Prometheus, InfluxDB, M3, Mimir/Cortex ingesters), observability platforms where every unique label set is a
//! "series", cardinality limits (InfluxDB max-series-per-database, Prometheus series limits), retention-by-dropping-blocks.
//! Course: CMU Database Group time-series talks, Fall 2017 (InfluxDB storage engine).
//!
//! WHAT: samples (timestamp, f64) belong to a SERIES identified by a sorted label set (measurement is the label `__name__`). Reads select series
//! by label matchers, then read their samples in a time range, then optionally downsample by a step with an aggregate.
//! HOW (one struct `Engine` over a simulated `Disk { wal, blocks, floor }` so a crash is "drop memory, keep Disk"):
//! * INDEX: every `(label, value)` has a sorted POSTINGS list of series ids. `=` is one list; `=~`/`!=`/`!~` evaluate the predicate on the values
//!   of that label and union/complement lists (a series lacking the label counts as value ""). Several matchers INTERSECT their lists with a
//!   GALLOPING (exponential + binary) search so a short list against a huge one costs O(small * log big), not O(big).
//! * WRITE PATH: validate (floor, series limit) -> append ONE checksummed WAL record (new series definitions + samples) -> insert into the HEAD (a
//!   per-series ordered map; same timestamp = last write wins; out-of-order is simply accepted, and counted).
//! * FLUSH: head samples older than `upto` become an immutable BLOCK (per series a compressed chunk: delta-of-delta varint timestamps, byte-trimmed
//!   XOR values), then the WAL is rewritten from what remains in the head. A flush after old data arrived makes OVERLAPPING blocks;
//!   newer block id wins on a conflicting timestamp.
//! * COMPACTION ("vertical"): connected groups of time-overlapping blocks are merged into one new block that records its `parents`; tombstones and
//!   data below the retention floor are applied physically. Publishing = add the new block, then remove parents; a crash between leaves both, and
//!   recovery deletes any block that is a parent of another (Prometheus does the same via `parents` in meta.json).
//! * RETENTION: a durable `floor`; whole blocks below it are dropped, the rest are filtered at read and trimmed at the next compaction; writes below
//!   the floor are rejected. TOMBSTONES: `delete` removes head samples now and records (series, range) on each overlapping block (not on blocks
//!   flushed later, so later writes in the range are visible).
//! * QUERY: `query_raw` skips blocks by [mint,maxt]; `downsample` buckets by step and aggregates (sum/avg/min/max/count/last/rate; rate sums
//!   increases and treats a drop as a counter RESET). STALENESS: a special NaN bit pattern (Prometheus's) marks "series ended"; aggregates ignore it
//!   and `last` returns nothing when the newest sample in a bucket is stale; `eval_at` implements the lookback rule.
//! * CARDINALITY: series count multiplies across label dimensions; a high-cardinality label (user id, request id) makes the index (not the samples)
//!   the bottleneck. The demo prints growth and enforces a series limit.
//! TESTS: 2000 random workloads of write/query/flush/compact/delete/retention/crash+recover (clean crash, torn WAL tail, crash after a flush wrote
//! its block, crash after a compaction wrote its block) checked against a brute-force oracle after every op batch; no acknowledged sample is ever lost.
//!
//! Read: Prometheus TSDB blog series by Ganesh Vernekar  https://ganeshvernekar.com/blog/prometheus-tsdb-the-head-block/
//! Read: Prometheus storage docs  https://prometheus.io/docs/prometheus/latest/storage/
//! Read: InfluxDB 1.x storage engine (TSM, WAL, cache)  https://docs.influxdata.com/influxdb/v1/concepts/storage_engine/
//! Read: Pelkonen et al., "Gorilla" (VLDB 2015)  https://www.vldb.org/pvldb/vol8/p1816-teller.pdf
//!
//! TRY NEXT:
//!   - [S] `intersect` gallops from the smaller list. Replace it with a plain two-pointer merge and re-run the demo: predict the comparison ratio for a
//!     list of 10 against 1,000,000 ids, then measure with the counters in `gallop_demo`.
//!   - [S] Change `Failpoint::AfterNewBlock` so recovery does NOT remove parent blocks. Which workload assertion fails first, and why is the duplicate data
//!     not simply harmless?
//!   - [M] Add leveled compaction (merge the oldest 4 adjacent non-overlapping blocks). The overlap-only rule relies on "a merged block overlaps no other
//!     block" for id precedence; what invariant must you add so newer data still wins?
//!   - [M] Port the `Matcher` set to a `label_names(matchers)` / `label_values(name, matchers)` API like Prometheus's /api/v1/labels and check it against the oracle.
//!   - [A] PROJECT: replace `encode_chunk` with the real Gorilla bit stream from the `timeseries_gorilla` recipe and measure bytes/sample per block; then feed the
//!     `downsample` output into `timeseries_sketches_downsampling_anomaly`'s anomaly detectors for a mini alerting pipeline.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order. The bytes first: codec (varints, CRC, the chunk format), then how series are
// named and found: matchers and postings. query holds the aggregates the read path applies. disk is what survives a
// crash (the WAL, the blocks, the floor). engine is the write and read paths, compaction the maintenance jobs, and
// recovery rebuilds an engine from a disk.
mod codec; // varints, a read cursor, CRC-32, the block chunk format
mod compaction; // flush, compact, retention, delete
mod disk; // WAL records, blocks, the disk, failpoints, errors and counters
mod engine; // the engine: write path, series selection, read path
mod matchers; // label sets, a tiny anchored regex, label matchers
mod postings; // galloping intersect, union, difference
mod query; // aggregates, downsampling, staleness, lookback
mod recovery; // replay the WAL, finish an interrupted compaction

pub mod checks;
mod corpus; // seeded randomness for the checks

pub use corpus::Rng;
