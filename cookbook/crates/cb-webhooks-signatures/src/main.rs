//! The demo: the checks without a network, then the eight sections over a loopback server, in order. It prints the
//! wire transcripts and the sender's log.   Run: cargo run --release -p cb-webhooks-signatures

use webhooks_signatures::checks::{self, World};

#[tokio::main]
async fn main() {
    checks::check_known_answers();
    checks::check_against_python();
    checks::check_verifier();
    checks::check_hand_off_failure();
    checks::check_two_copies_at_once();

    let mut w = World::start().await;
    checks::check_backoff(w.client());
    checks::redirects_are_not_followed(&w).await;
    checks::signed_delivery(&w).await;
    checks::duplicates(&w).await;
    checks::attacks_are_rejected(&w).await;
    checks::raw_bytes(&w).await;
    checks::retries(&mut w).await;
    checks::dead_letters(&mut w).await;
    checks::secret_rotation(&w).await;
    checks::presigned_after_the_window(&w).await;
    checks::finish(w).await;
    println!("OK: all webhook assertions passed");
}
