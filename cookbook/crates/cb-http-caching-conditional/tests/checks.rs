//! Every check of the demo. The edge cases run without a network. Each section over the wire gets a fresh server, so
//! its hit counts start at zero, and runs as its own test.

use http_caching_conditional::checks::{self, World};

#[test]
fn parsers_at_their_edges() {
    checks::edge_cases();
}

#[test]
fn cache_control_directives_parse() {
    checks::cache_control();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn strong_etags_and_dates_give_304() {
    let w = World::start().await;
    checks::validators(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_client_cache_counts_its_network_hits() {
    let w = World::start().await;
    checks::client_cache(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn negotiation_says_vary_and_gzip_decodes_to_the_same_bytes() {
    let w = World::start().await;
    checks::negotiation(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn byte_ranges_and_a_resumed_download() {
    let w = World::start().await;
    checks::ranges(&w).await;
    checks::resumable_download(&w).await;
    w.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preconditions_stop_a_lost_update() {
    let w = World::start().await;
    checks::preconditions(&w).await;
    w.shutdown().await;
}
