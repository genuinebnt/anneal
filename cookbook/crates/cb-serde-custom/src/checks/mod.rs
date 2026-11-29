//! The checks, one per layer. The binary runs them in order and each prints its line of the report; `cargo test` runs
//! each one as a test (`tests/checks.rs`). Each panics with a clear message when something is wrong.

mod attributes; // layer 2: every attribute, and the errors they produce
mod borrow_seed; // layers 3 and 4: pointer-range checks and seeds
mod format; // layer 5a: exact bytes and 2000 random round trips against JSON
mod fuzz; // layer 5b: truncations, byte flips, noise and targeted attacks never panic
mod impls; // layer 1: hand-written impls, round trips and error messages

pub use attributes::attributes_demo;
pub use borrow_seed::{borrowed_demo, seed_demo};
pub use format::format_demo;
pub use fuzz::fuzz_demo;
pub use impls::custom_impls_demo;
