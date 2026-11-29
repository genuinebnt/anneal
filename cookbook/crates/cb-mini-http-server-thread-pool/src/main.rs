//! The demo: runs every check in order (the same ones `cargo test` runs), printing each `[ok]` line, and ends with the
//! load test of three servers.   Run: cargo run --release -p cb-mini-http-server-thread-pool

use mini_http_server_thread_pool::checks::{self, Fixture};

fn main() {
    println!(
        "=== mini HTTP/1.1 server on std::net: thread pool, keep-alive, pipelining, router, static files ==="
    );
    checks::quiet_handler_panics();
    checks::building_blocks();
    let fx = Fixture::new();
    checks::main_server(&fx);
    checks::keep_alive(&fx);
    checks::saturation(&fx);
    checks::handler_panic(&fx);
    checks::graceful_shutdown(&fx);
    checks::load_comparison(&fx);
    drop(fx); // removes the static site
    println!("\nALL CHECKS PASSED");
}
