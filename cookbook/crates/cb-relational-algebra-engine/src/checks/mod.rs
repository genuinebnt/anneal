//! The checks, one public function per section of the demo. Each prints its line of the report and panics with a
//! clear message when something is wrong. The demo binary runs them all; `cargo test` runs each one as a test
//! (`tests/checks.rs`), where the printing is captured.

mod oracles; // operators against naive implementations, the type checker, bags against sets
mod random; // seeded random databases and the plans each rule must fire on
mod rewrites; // every rule preserves the bag result; the optimizer demo

pub use oracles::{operator_test, set_vs_bag, type_test};
pub use rewrites::{optimizer_demo, rewrite_test};
