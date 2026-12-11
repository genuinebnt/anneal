//! RECIPE 4118 (database): optimizer calibration, fitting a cost model to the machine and the data.
//! LEVEL: advanced
//! Use in: understanding why a planner with a perfect search still picks bad plans, what `random_page_cost` and friends are really
//! estimating, how to fit them from measurements, and how to tell a wrong constant from a wrong cardinality estimate.
//! Run: cargo run --release -p cb-optimizer-calibration
//!
//! WHAT: a planner's mistakes have two sources, and this crate separates them.
//! * `engine.rs`: two tables, ten physical plans for `R JOIN S WHERE x BETWEEN .. AND y BETWEEN ..`, and an executor whose operators count what
//!   they do (tuples scanned, index entries walked, random fetches, hash builds and probes, comparisons) as they run.
//! * `model.rs`: statistics (histograms), selectivity estimates, the predicted counters of each plan from *estimated* cardinalities, and the
//!   cost model: cost = weights . counters.
//! * `fit.rs`: non-negative least squares to learn the weights from (counters, time) pairs, rank correlation, q-error, and `fit_alpha`, which
//!   learns from executed queries how correlated two predicates are.
//! * `regret.rs`: the measure that matters: run the plan the model chose, divide its time by the best plan's.
//!
//! The tests check every plan against every other for the same answer, check predicted counters against measured ones when the cardinalities are
//! exact, recover known weights from noisy data, and compare the regret of every combination of {default, calibrated} constants and
//! {independence, learned, exact} cardinalities.
//!
//! COMMON USES: PostgreSQL's `seq_page_cost`, `random_page_cost`, `cpu_tuple_cost` and `effective_cache_size`, `pg_stat_statements` plus
//! `EXPLAIN ANALYZE` tuning, extended statistics (correlated columns), DB2's LEO and Oracle's cardinality feedback, SQL Server's
//! cardinality estimator versions, CockroachDB's and TiDB's cost-factor tuning.
//! Read: https://www.postgresql.org/docs/current/runtime-config-query.html#RUNTIME-CONFIG-QUERY-CONSTANTS , Leis et al., "How Good Are Query
//! Optimizers, Really?" (VLDB 2015), and Stillger et al., "LEO: DB2's Learning Optimizer" (VLDB 2001)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod engine;
pub mod fit;
pub mod model;
pub mod regret;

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
    /// uniform in [0, 1)
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}
