//! The demo: the JWT rules and attacks first (pure, no server), then every scheme over HTTP on a loopback port, with
//! credentials redacted in the transcripts.   Run: cargo run --release -p cb-auth-basic-bearer-jwt

use auth_basic_bearer_jwt::checks;

#[tokio::main]
async fn main() {
    checks::run_through(checks::SECTIONS).await;
    println!("\nall authentication assertions passed");
}
