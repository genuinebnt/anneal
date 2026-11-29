//! The demo: eleven sections against one flaky server, each printing its wire transcript.
//!   Run: cargo run --release -p cb-http-client-resilience

use http_client_resilience::checks::{self, World};

#[tokio::main]
async fn main() {
    let w = World::start().await;
    checks::retries(&w).await;
    checks::breaker(&w).await;
    checks::load(&w).await;
    checks::transfers(&w).await;
    println!("\nOK: all client resilience assertions passed");
}
