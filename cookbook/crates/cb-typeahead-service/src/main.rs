//! The demo: runs the six sections of checks in order and prints their report: the building blocks, the engine
//! against a brute-force oracle, cache invalidation, the two stores under load, an HTTP transcript and concurrent
//! clients.   Run: cargo run --release -p cb-typeahead-service

use typeahead_service::checks;

#[tokio::main]
async fn main() {
    println!(
        "=== type-ahead service: trie + trigram index + LRU + live updates (axum on loopback) ==="
    );
    let out = &mut std::io::stdout();
    checks::building_blocks(out);
    let mut corpus = checks::oracle_equality(out);
    checks::cache_invalidation(out, &mut corpus);
    let chosen = checks::choose_store(out, &mut corpus);
    checks::http_transcript(out, chosen).await;
    checks::concurrency(out, &mut corpus, chosen).await;
    println!("\nALL CHECKS PASSED");
}
