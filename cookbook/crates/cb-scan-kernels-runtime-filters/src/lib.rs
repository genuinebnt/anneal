//! RECIPE 4108 (database): column-scan kernels and join runtime filters.
//! LEVEL: advanced
//! Use in: understanding why vectorised engines (DuckDB, Velox, Photon, ClickHouse) scan fast, what a selection vector is, and how a
//! hash join tells the scan of its big side what to skip.   Run: cargo run --release -p cb-scan-kernels-runtime-filters
//!
//! WHAT: two things a modern analytical engine does between the file and the join.
//! * `kernels.rs`: turn a predicate over a column into a SELECTION VECTOR (the indexes that pass), four ways: a branch per row, no
//!   branch, auto-vectorised bitmaps, and AVX2 with a compress table (compare 8 rows, movemask, table lookup, permute, store). Plus
//!   a fused `sum(x) where x < c`. Every variant is tested against the obvious one on every length and on edge values.
//! * `rtfilter.rs`: RUNTIME FILTERS. A hash join builds its small side first; it then pushes a min/max range and a blocked Bloom
//!   filter into the scan of the big side, so blocks and rows that cannot match are never probed.
//!
//! The speed claims in the README come from `main.rs`, which times each variant on this machine; the tests assert only correctness,
//! because a timing assertion is a flaky test.
//!
//! COMMON USES: DuckDB, Velox, Photon, ClickHouse, Arrow compute kernels (filter and take), Spark's runtime filters, Trino's dynamic
//! filtering, Impala's runtime filters, Postgres hash joins with Bloom filters in extensions.
//! Read: https://dl.acm.org/doi/10.1145/3299869.3314033 (Lang et al., "Performance-Optimal Filtering: Bloom overtakes Cuckoo") ,
//! https://www.cidrdb.org/cidr2005/papers/P19.pdf (MonetDB/X100) and https://duckdb.org/docs/internals/vector
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod kernels;
pub mod rtfilter;
