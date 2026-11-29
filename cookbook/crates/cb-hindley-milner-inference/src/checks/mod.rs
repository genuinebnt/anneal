//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with the old message when something is
//! wrong.

mod fuzz; // the soundness and principality fuzz, and ill-typed terms rejected
mod generate; // the seeded generator and type-directed term generation
mod suites; // principal types, rejections with spans, programs that run

pub use fuzz::fuzz;
pub use generate::Rng;
pub use suites::{principal_types, rejections, runs};

/// The seed the report uses. The fuzz draws every random term from one generator, in the report's order.
pub const SEED: u64 = 0x1234_5678_9ABC_DEF1;
