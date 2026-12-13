//! The checks. The demo binary runs them all and prints what they find; `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod demos; // gapfill, pruning and compression, one continuous aggregate
mod oracle; // keeps every row and recomputes everything
mod random; // the seeded generator and exact values
mod workload; // random operation sequences against the oracle

pub use demos::{demo_cagg, demo_pruning_and_compression, test_gapfill};
pub use random::Rng;
pub use workload::random_workloads;

/// The seed the demo binary starts from.
pub const SEED: u64 = 0x7157_E5A6_0862;
