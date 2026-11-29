//! The checks and the measurements. The demo binary runs them all and prints what they find; `cargo test` runs each
//! one as a test (`tests/checks.rs`). Each panics with a clear message when an answer is wrong. Timings are printed,
//! never asserted: they depend on the machine and its core count.

mod correctness; // the worked example, the differential test, exchanges, stealing
mod measure; // scaling against Amdahl, the skew table, parallel sorts

pub use correctness::{differential_queries, exchange_tests, stealing_tests, worked_example};
pub use measure::{scaling_tables, skew_table, sort_and_exchange_demo};
