//! The demo: every check in order. With the argument `proxy-child <port>` it is the child process of the proxy check.
//!   Run: cargo run --release -p cb-fetch-policy

use fetch_policy::checks;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "proxy-child") {
        return checks::proxy_child(args[2].parse().unwrap()).await;
    }
    checks::address_text_checks();
    checks::random_address_checks();
    checks::public_address_checks();
    checks::lookup_checks().await;
    checks::pinning_checks().await;
    checks::rebinding_checks().await;
    checks::redirect_checks().await;
    checks::limit_checks().await;
    checks::proxy_checks(&std::env::current_exe().unwrap()).await;
    println!("all fetch policy checks passed");
}
