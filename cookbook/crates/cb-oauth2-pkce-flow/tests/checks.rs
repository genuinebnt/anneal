//! Every section of the demo's checks, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too and prints their transcripts. They are the same checks in the same words.
//!
//! The sections build on each other (section 3 refreshes the tokens section 1 got), so each test starts fresh servers
//! and runs every section up to its own. A broken section fails its own test and every test after it.

use oauth2_pkce_flow::checks::{pkce_test_vector, run_through};

#[test]
fn s00_the_rfc_7636_test_vector() {
    pkce_test_vector();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s01_the_happy_path_through_the_full_redirect_chain() {
    run_through(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s02_the_resource_server_enforces_scopes() {
    run_through(2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s03_an_expired_access_token_is_refreshed_and_both_tokens_rotate() {
    run_through(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s04_reusing_a_refresh_token_revokes_its_family_only() {
    run_through(4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s05_a_stolen_code_is_useless_without_the_verifier() {
    run_through(5).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s06_a_replayed_code_revokes_its_tokens() {
    run_through(6).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s07_redirect_uri_must_match_exactly() {
    run_through(7).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s08_a_forged_state_is_rejected() {
    run_through(8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s09_downgrade_expiry_scope_and_deny() {
    run_through(9).await;
}
