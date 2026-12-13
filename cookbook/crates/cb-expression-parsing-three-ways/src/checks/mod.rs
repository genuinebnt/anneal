//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each panics with a message that names the input when something is wrong. Run them on
//! [`on_check_stack`](crate::on_check_stack).

mod cases;
mod generator;
mod limits;
mod random;
mod report;

pub use cases::{check_error_spans, check_recovery, check_tables};
pub use limits::check_depth_and_size;
pub use random::{check_fuzz, check_random};
pub use report::{bench, demo};
