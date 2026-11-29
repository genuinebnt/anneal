//! The checks. The demo binary runs them all and prints the plans and tables they show; `cargo test` runs each one as
//! a test (`tests/checks.rs`). Each panics with a clear message when an answer is wrong.

mod demos; // the COUNT bug, NOT IN with NULL, EXISTS and LATERAL
mod differential; // 600 random queries, and the cost table
mod random; // the seeded generator, random tables and subqueries

pub use demos::{demo_count_bug, demo_exists_and_lateral, demo_not_in};
pub use differential::{differential, scale_demo};
pub use random::Rng;

/// The seed the demo binary starts from.
pub const SEED: u64 = 0x5eed_0752;
