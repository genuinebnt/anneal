//! RECIPE 863 (database): time-series joins and alignment: ASOF/window/interval joins, resampling and gap filling, ordering and duplicate policies, DST-safe integer time math.
//! LEVEL: intermediate
//! Use in: joining trades to the latest quote, sensor streams to reference data, aligning irregular series to a regular grid, daily rollups in a local time zone.   Run: cargo run --release -p cb-asof-joins-gap-filling
//! COMMON USES: ASOF JOIN in kdb+/q (`aj`), DuckDB, ClickHouse, QuestDB and Snowflake; pandas `merge_asof` and `resample().ffill()`; TimescaleDB
//! `time_bucket_gapfill` + `locf`/`interpolate`; Flink/Beam interval joins; finance (trade/quote alignment), IoT (sensor fusion), observability (aligning metrics).
//! Course: CMU 15-445/721 (join algorithms: sort-merge, index/binary-search joins); kdb+ `aj` documentation for the trade/quote use case.
//!
//! WHAT: ordinary equi-joins need equal keys; time series almost never have equal timestamps. The ASOF join matches each LEFT row to the right row
//! "as of" its time. Everything hinges on precise semantics for ties, tolerance and direction, so this file pins them and tests each against a
//! brute-force O(n*m) oracle.
//! SEMANTICS (per join key `by`): BACKWARD = latest right row with ts <= t (ts < t when `allow_exact` is off); FORWARD = earliest with ts >= t;
//! NEAREST = smaller |dt|, ties go BACKWARD. TOLERANCE bounds |dt|; a match farther away is "no match" (None), not the next best. Several right rows
//! with the SAME timestamp: `DupPolicy::First`/`DupPolicy::Last` picks the earliest/latest in input order. `skip_nan` treats right rows whose value is NaN as absent
//! (so the join returns the last VALID observation).
//! HOW: right rows are grouped per key into runs of equal timestamps. MERGE join: per-key pointers only move forward while the (sorted) left advances,
//! O(n+m) overall. BINARY-SEARCH join: `partition_point` per left row, O(n log m), and the left side need not be sorted. Both feed the same `choose`.
//! WINDOW JOIN: all right rows within [t-a, t+b] (sliding pointers). INTERVAL JOIN: pairs of half-open intervals that overlap, by a sweep over interval starts
//! with an active set per side. RESAMPLE: bucket mean (NaN ignored) then a fill rule: null, zero, forward-fill buckets, last raw observation (an asof join of the
//! grid onto the data), or linear interpolation between in-window neighbours.
//! ORDER POLICIES: `Reject` out-of-order input or stable-`Sort` it; duplicates (same ts and key) are kept, first/last wins, averaged or an error.
//! TIME ZONES: a calendar-free integer implementation of civil dates (days <-> y/m/d), a US-style DST rule, and local-to-UTC conversion that reports GAPS
//! (nonexistent local times) and FOLDS (ambiguous ones). Local days are 23/24/25 hours long; bucketing by `ts - ts % 86400` is wrong for local days.
//!
//! Read: pandas `merge_asof` and ClickHouse/DuckDB ASOF JOIN docs (semantics of direction, tolerance, allow_exact_matches; cited by title)
//! Read: Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms"  https://howardhinnant.github.io/date_algorithms.html
//! Read: TimescaleDB docs, time_bucket_gapfill, locf, interpolate  https://docs.timescale.com/use-timescale/latest/hyperfunctions/
//!
//! TRY NEXT:
//!   - [S] Flip the NEAREST tie-break in `choose` to prefer FORWARD. Predict which of the three random tests fail (merge, bsearch, oracle?) and why only the
//!     oracle should need a one-line change as well.
//!   - [S] Make tolerance exclusive (`dt < tol`). Which entries of the "match rate vs tolerance" table move, and does the monotonicity assert still hold?
//!   - [M] Make `DupPolicy::Mean` meaningful in the asof join (`choose` currently treats it like `Last`): return the average of the equal-timestamp run, which means
//!     returning a value instead of a row index. Extend `asof_oracle`; what does the mean imply for `skip_nan`?
//!   - [M] Add `local_day_buckets(ts_list)` using `local_day_start_utc` and show that hourly data on the fall-back day lands 25 samples in one bucket; compare with UTC bucketing.
//!   - [A] PROJECT: use `asof_bsearch` to join the downsampled output of `tsm_time_series_engine` (series A) to another series B by tolerance, then run the anomaly
//!     detectors of `timeseries_sketches_downsampling_anomaly` on the ratio A/B.

// Read the modules in this order: events (rows and the order and duplicate policies), asof (the ASOF join, two ways,
// and its oracle), window (window and interval joins), resample (grids and fill rules) and civil_time (local days and
// DST). Each stage is a set of plain functions over slices, with a brute-force oracle next to the fast version.
mod asof; // the ASOF join: merge, binary search and the oracle
mod civil_time; // y/m/d <-> days, a DST rule, local -> UTC with gaps and folds
mod events; // events, order and duplicate policies
mod resample; // buckets and fill rules
mod window; // window join and interval join

pub mod checks;
