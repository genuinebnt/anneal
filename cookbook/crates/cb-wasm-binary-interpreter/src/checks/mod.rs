//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each returns what it counted and panics with a message that names the case when something is
//! wrong.

mod programs;
mod random;
mod validation;

pub use programs::{leb_tests, memory_and_table_tests, program_tests, trap_tests};
pub use random::{FuzzCounts, differential, fuzz};
pub use validation::validation_tests;
