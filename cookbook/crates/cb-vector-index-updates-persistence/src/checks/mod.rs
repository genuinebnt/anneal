//! The checks: the four parts of the old single file. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all in order, printing their reports as they go. Each panics with a message when an invariant
//! breaks.

mod concurrency; // part D: readers against a writer that compacts
mod delete_strategies; // part A: tombstone, repair and rebuild on one graph
mod large; // part B: a large store, compaction, restart, the segment format
mod model; // part C: random operation sequences with crashes against an oracle
mod support; // recall, the exact oracle, clustered data

pub use concurrency::part_d_concurrency;
pub use delete_strategies::part_a_delete_strategies;
pub use large::part_b_large_scenario;
pub use model::part_c_model_test;
