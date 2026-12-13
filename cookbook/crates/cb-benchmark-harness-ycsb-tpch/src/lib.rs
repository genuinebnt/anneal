//! RECIPE 4111 (database): database benchmarks, YCSB and TPC-H, built so that the numbers mean something.
//! LEVEL: advanced
//! Use in: choosing and reading a database benchmark, writing one for your own store, and noticing when a result is meaningless.
//! Run: cargo run --release -p cb-benchmark-harness-ycsb-tpch
//!
//! WHAT: the two benchmarks every database paper reports, rebuilt small enough to read, plus the checks they leave out.
//! * `ycsb.rs`: the Yahoo! Cloud Serving Benchmark. The zipfian generator exactly as YCSB computes it (Gray et al.), the scrambled
//!   and "latest" variants, hotspot and uniform, workloads A to F, a `Store` trait with two toy stores, and a runner that VERIFIES
//!   every value it reads (YCSB has a data-integrity option for this, off by default). Two experiments show why the distribution matters: how much of a 1% cache the
//!   skew fills, and how unevenly hot keys land on range partitions with and without scrambling.
//! * `sim.rs`: closed-loop versus open-loop load in virtual time, so the coordinated-omission gap is exact and repeatable.
//! * `tpch.rs`: a TPC-H-LIKE data generator (the schema, the key ratios and the date rules, not the official dbgen) and queries Q1
//!   (scan and aggregate), Q3 (a three-way join with top-k) and Q6 (selective scan). Money is integer cents, so sums are exact.
//!
//! The results are NOT valid TPC-H or YCSB results and must not be compared with published ones: the data is not dbgen's, the answers
//! were not checked against the official answer sets, and one machine at one scale factor is not a benchmark report. The tests check
//! correctness: Q1 and Q6 agree with the tiny SQL engine, and all three queries agree with a plain row-wise reference.
//!
//! COMMON USES: comparing key-value stores and NoSQL databases (YCSB: RocksDB, Cassandra, MongoDB, DynamoDB, TiKV), comparing
//! analytical engines (TPC-H: DuckDB, ClickHouse, Snowflake, Trino, Umbra), regression-testing a database's performance in CI.
//! Read: https://dl.acm.org/doi/10.1145/1807128.1807152 (Cooper et al., "Benchmarking Cloud Serving Systems with YCSB", SoCC 2010),
//! https://www.tpc.org/tpch/ (the specification) and https://www.vldb.org/pvldb/vol9/p204-leis.pdf (Leis et al., "How Good Are
//! Query Optimizers, Really?")
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was
#![allow(clippy::needless_range_loop)] // loops over row ids index several parallel columns at once

pub mod sim;
pub mod tpch;
pub mod ycsb;
