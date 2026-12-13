//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each returns what it counted and panics with a message that names the stage when something is
//! wrong.

mod pipeline;
mod pitfalls;
mod random;

pub use pipeline::Report;
pub use pitfalls::{Pitfalls, test_out_of_ssa_pitfalls, test_sequentialiser};
pub use random::{Summary, random_programs};
// The report's parts, so code outside can name them.
pub use crate::opt::OptStats;
pub use crate::out_of_ssa::LowerStats;
