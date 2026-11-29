//! The checks, one public function per section of the demo. Each prints its section of the report and panics with
//! a clear message when something is wrong. The demo binary runs them all; `cargo test` runs each one as a test
//! (`tests/checks.rs`), where the printing is captured.

mod part1_schemes; // what to log: hazards, checkpoints, log volume, the crash test
mod part2_group_commit; // group commit, injected device crashes, asynchronous commit
mod part3_ring; // the log buffer ring under 8 writer threads

pub use part1_schemes::{checkpoint_points_demo, crash_tests, logical_hazards, size_and_time};
pub use part2_group_commit::{async_commit_demo, crash_injection, group_commit_demo};
pub use part3_ring::ring_demo;
