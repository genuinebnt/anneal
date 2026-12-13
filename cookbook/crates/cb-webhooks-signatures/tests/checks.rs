//! Every check of the demo. The ones without a network are one test each. The eight sections over the loopback
//! server build on each other (one receiver, one clock, one sender), so one test runs them in order, as the binary
//! does.

use webhooks_signatures::checks::{self, World};

#[test]
fn hmac_matches_known_answers() {
    checks::check_known_answers();
}

#[test]
fn hmac_matches_python_on_4214_keys_and_messages() {
    checks::check_against_python();
}

#[test]
fn the_verifier_refuses_damaged_headers() {
    checks::check_verifier();
}

#[test]
fn a_failed_hand_off_is_not_answered_2xx() {
    checks::check_hand_off_failure();
}

#[test]
fn two_copies_at_once_are_handed_on_once() {
    checks::check_two_copies_at_once();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_eight_sections_over_a_loopback_server() {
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
}
