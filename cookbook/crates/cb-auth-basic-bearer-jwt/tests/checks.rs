//! Every section of the demo's checks, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too and prints their reports and transcripts. They are the same checks in the same words.
//!
//! The HTTP sections build on each other (the access log section looks for the tokens of the sections before it), so
//! each HTTP test starts a fresh server and runs every section up to its own. A broken section fails its own test and
//! every test after it.

use auth_basic_bearer_jwt::checks::{jwt_unit_tests, run_through};

#[test]
fn s1_jwt_validation_rules_and_attacks() {
    jwt_unit_tests();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s2_http_basic_challenges_and_checks_credentials() {
    run_through(2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s3_an_api_key_tells_401_from_403() {
    run_through(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s4_opaque_bearer_tokens() {
    run_through(4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s5_the_claims_extractor_rejects_every_forged_token() {
    run_through(5).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s6_a_valid_token_with_too_small_a_scope_is_403() {
    run_through(6).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s7_refresh_tokens_rotate_and_reuse_revokes_the_family() {
    run_through(7).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s8_the_access_log_holds_no_secret() {
    run_through(8).await;
}
