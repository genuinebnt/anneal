//! Every section of the demo, each group on a fresh flaky server, so the server's counters start at zero.

use http_client_resilience::checks::{self, World};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retries_back_off_and_never_repeat_an_unsafe_post() {
    let w = World::start().await;
    checks::retries(&w).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_open_breaker_fails_fast_without_calling_the_server() {
    let w = World::start().await;
    checks::breaker(&w).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_semaphore_caps_load_and_a_hedge_beats_a_straggler() {
    let w = World::start().await;
    checks::load(&w).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pooling_resuming_and_size_limits() {
    let w = World::start().await;
    checks::transfers(&w).await;
}
