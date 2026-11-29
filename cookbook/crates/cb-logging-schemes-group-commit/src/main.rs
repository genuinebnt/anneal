//! The demo: runs every check (the same ones `cargo test` runs), and each prints its section of the report. The
//! throughput and latency figures depend on the machine; they are printed, never asserted.
//!    Run: cargo run --release -p cb-logging-schemes-group-commit

use logging_schemes_group_commit::checks;

fn main() {
    checks::logical_hazards();
    checks::checkpoint_points_demo();
    checks::size_and_time();
    checks::crash_tests();
    checks::async_commit_demo();
    checks::group_commit_demo();
    checks::crash_injection();
    checks::ring_demo();
    println!("all logging / group commit checks passed");
}
