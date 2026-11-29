//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with a message that names the arms and
//! the value when a compiler or a warning is wrong.

mod classic; // three booleans, list zip, disjoint pairs, red-black balance
mod diagnostics; // range and guard warnings, or-patterns with guards
mod differential; // random matches against the naive matcher and brute force
mod inputs; // the generator, the brute-force universe, random arms

pub use classic::{classic_examples, red_black_balance};
pub use diagnostics::diagnostics_demo;
pub use differential::random_differential;
pub use inputs::Rng;

/// The seed the report uses for its 3000 random matches.
pub const SEED: u64 = 0x0815_DEC1_5104_77EE;
