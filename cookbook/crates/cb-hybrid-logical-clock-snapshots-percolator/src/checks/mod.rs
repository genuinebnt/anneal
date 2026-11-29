//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in this order,
//! and prints the lines they return. Each panics with a message that names the seed when something is wrong.

mod calvin; // replicas against serial execution, and the injected ordering bug
mod percolator; // the crash sweep, write skew, random schedules, injected bugs

pub use calvin::check_calvin;
pub use percolator::{check_crash_sweep, check_percolator, check_write_skew};
