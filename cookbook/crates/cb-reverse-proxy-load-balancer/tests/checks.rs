//! Every section of the demo's checks, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too and prints their transcripts. They are the same checks in the same words.
//!
//! Later sections see what earlier ones did (the strategy in use, the request ids handed out), so each test starts
//! fresh servers and runs every section up to its own. A broken section fails its own test and every test after it.

use reverse_proxy_load_balancer::checks::run_through;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s1_one_request_through_both_legs() {
    run_through(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s2_hop_by_hop_headers_are_stripped_both_ways() {
    run_through(2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s3_forwarded_headers_are_overwritten_or_extended_for_trusted_peers() {
    run_through(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s4_request_ids_are_propagated_or_replaced() {
    run_through(4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s5_bodies_stream_through_the_proxy() {
    run_through(5).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s6_the_strategies_give_their_exact_distributions() {
    run_through(6).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s7_active_health_checks_take_a_backend_out_and_back() {
    run_through(7).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s8_retries_ejection_timeouts_and_error_mapping() {
    run_through(8).await;
}
