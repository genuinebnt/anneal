//! The demo: every check in order, one line each.   Run: cargo run --release -p cb-polite-fetching

use polite_fetching::checks;

#[tokio::main]
async fn main() {
    checks::robots_checks();
    checks::random_robots_checks();
    checks::retry_after_checks();
    checks::pace_checks();
    checks::simulated_visits();
    checks::user_agent_check().await;
    println!("all polite fetching checks passed");
}
