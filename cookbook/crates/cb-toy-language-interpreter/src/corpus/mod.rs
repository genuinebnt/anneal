//! The programs the checks run: the hand-written suite with exact expected results, and a seeded generator of random
//! programs for the differential test.

mod cases;
mod generator;

pub use cases::{Case, compile_error_cases, suite};
pub use generator::gen_program;
