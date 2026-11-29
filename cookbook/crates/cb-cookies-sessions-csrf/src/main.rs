//! The demo: the jar rules and the session store first (pure, no server), then five flows through a real server on
//! a loopback port, with the cookie jar handled by hand.   Run: cargo run --release -p cb-cookies-sessions-csrf

use cookies_sessions_csrf::checks;

#[tokio::main]
async fn main() {
    checks::run_through(checks::SECTIONS).await;
    println!("all cookie / session / CSRF assertions passed");
}
