//! The demo: CORS on the wire, the browser's side, then the hardened server, each with its transcript.
//!   Run: cargo run --release -p cb-cors-security-headers

use cors_security_headers::checks::{self, World};

#[tokio::main]
async fn main() {
    let w = World::start().await;
    checks::simple_vs_preflight(&w).await;
    checks::compare_layers(&w).await;
    checks::browser_vs_server(&w).await;
    checks::wildcard_with_credentials();
    checks::hardening(&w).await;
    w.shutdown().await;
    println!("all CORS / hardening assertions passed");
}
