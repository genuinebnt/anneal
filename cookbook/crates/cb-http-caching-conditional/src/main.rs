//! The demo: the parsers at their edges, then seven sections over a loopback server, each printing its wire
//! transcript.   Run: cargo run --release -p cb-http-caching-conditional

use http_caching_conditional::checks::{self, World};

#[tokio::main]
async fn main() {
    let w = World::start().await;
    checks::edge_cases();
    checks::validators(&w).await;
    checks::cache_control();
    checks::client_cache(&w).await;
    checks::negotiation(&w).await;
    checks::ranges(&w).await;
    checks::resumable_download(&w).await;
    checks::preconditions(&w).await;
    w.shutdown().await;
    println!("all caching / conditional-request assertions passed");
}
