//! The demo: checks the RFC 7636 test vector, starts the three servers on loopback ports and runs the nine sections of
//! checks in order, printing every hop of every redirect chain.   Run: cargo run --release -p cb-oauth2-pkce-flow

use oauth2_pkce_flow::checks;

#[tokio::main]
async fn main() {
    checks::run_through(checks::SECTIONS).await;
    println!("OK: all OAuth 2.0 + PKCE assertions passed");
}
