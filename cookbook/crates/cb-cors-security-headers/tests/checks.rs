//! Every check of the demo. Each test that needs the wire gets fresh servers, so a write count or a rate window starts
//! at zero.

use cors_security_headers::checks::{self, World};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_simple_request_and_a_preflight_on_the_wire() {
    let w = World::start().await;
    checks::simple_vs_preflight(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_hand_written_layer_matches_tower_http_on_10_scenarios() {
    let w = World::start().await;
    checks::compare_layers(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_browser_blocks_reading_but_the_server_still_runs_the_request() {
    let w = World::start().await;
    checks::browser_vs_server(&w).await;
    w.shutdown().await;
}

#[test]
fn tower_http_refuses_credentials_with_a_wildcard_origin() {
    checks::wildcard_with_credentials();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn headers_limits_timeouts_and_retry_after() {
    let w = World::start().await;
    checks::hardening(&w).await;
    w.shutdown().await;
}
