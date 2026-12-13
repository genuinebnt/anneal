//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each panics with a message that names the input when something is wrong, and returns what it
//! counted.

mod demo;
mod generator;
mod pathological;
mod properties;

pub use demo::demo;
pub use pathological::pathological_inputs;
pub use properties::{fuzz_never_panics, round_trip, round_trip_property, spec_examples};
