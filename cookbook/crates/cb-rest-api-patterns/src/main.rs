//! The demo: starts the API on a loopback port and runs the thirteen sections of checks in order, printing a `curl -v`
//! style transcript of every request.   Run: cargo run --release -p cb-rest-api-patterns

use rest_api_patterns::checks;

#[tokio::main]
async fn main() {
    checks::run_through(checks::SECTIONS).await;
    println!("\nOK: all REST pattern assertions passed");
}
