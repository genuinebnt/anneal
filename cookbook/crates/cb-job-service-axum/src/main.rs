//! The demo: walks through the scenarios over the HTTP API, then runs every edge case (the same ones `cargo test`
//! runs). Logs go to stderr, the transcript to stdout.   Run: cargo run --release -p cb-job-service-axum

use job_service_axum::{checks, scenarios};

fn main() {
    scenarios::run_scenarios();
    checks::regressions();
    println!("all c06 job-service checks passed");
}
