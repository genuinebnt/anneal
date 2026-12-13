//! The demo: starts three backends and the proxy on loopback ports and runs the eight sections of checks in order,
//! printing both legs of the interesting requests.   Run: cargo run --release -p cb-reverse-proxy-load-balancer

use reverse_proxy_load_balancer::checks;

#[tokio::main]
async fn main() {
    checks::run_through(checks::SECTIONS).await;
    println!("\nOK: all reverse proxy / load balancer assertions passed");
}
