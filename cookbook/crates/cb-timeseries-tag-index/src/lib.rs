//! RECIPE 4116 (database): the tag index of a time-series database.
//! LEVEL: advanced
//! Use in: understanding how Prometheus, InfluxDB's TSI, VictoriaMetrics and Mimir find "the series with `job="api"` and `status!="200"`"
//! without scanning, and why high-cardinality labels and series churn, not sample volume, are what break them.
//! Run: cargo run --release -p cb-timeseries-tag-index
//!
//! WHAT: the index half of a time-series store. Samples live elsewhere (see the Gorilla and TSM recipes); this crate answers "which series?".
//! * `labels.rs`: a series is a sorted label set; its identity is the canonical string.
//! * `postings.rs`: sorted lists of series ids, with galloping intersection, union and difference, and a delta-varint compressed form with
//!   skip pointers and a seekable cursor.
//! * `matcher.rs`: `=`, `!=`, `=~`, `!~` matchers and a small anchored regex, with the rule that a missing label reads as the empty string.
//! * `index.rs`: the mutable index (label name -> value -> postings) and `select`, which follows the Prometheus rules for negative matchers.
//! * `db.rs`: a head index plus immutable compressed segments with time bounds, pruning, and retention.
//!
//! The tests compare `select` with a plain scan over random label sets and random matchers, and check each postings operation against
//! `BTreeSet`.
//!
//! COMMON USES: Prometheus and Mimir/Thanos/Cortex (head block postings and TSDB blocks), InfluxDB TSI, VictoriaMetrics' index, M3DB, and
//! any search engine's inverted index (the structure is the same; the series are the documents).
//! Read: https://ganeshvernekar.com/blog/prometheus-tsdb-the-head-block/ and https://ganeshvernekar.com/blog/prometheus-tsdb-persistent-block-and-its-index/
//! (Ganesh Vernekar's TSDB series), https://www.influxdata.com/blog/path-1-billion-time-series-influxdb-high-cardinality-indexing-ready-testing/
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod db;
pub mod index;
pub mod labels;
pub mod matcher;
pub mod postings;

/// A small deterministic generator (xorshift) so every run and every test is reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}
