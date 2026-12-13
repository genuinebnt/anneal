//! Every section of the demo, one test each. Each section makes its own in-memory database, so they can run side by
//! side.

use backend_password_accounts_totp_mfa::checks;

#[test]
fn the_primitives_match_the_published_vectors() {
    checks::vectors();
}

#[test]
fn register_verify_log_in_lock_and_reset() {
    checks::everyday_core();
}

#[test]
fn fixation_remember_me_theft_rehash_and_totp() {
    checks::intermediate();
}

#[tokio::test]
async fn the_http_layer_answers_401_and_423() {
    checks::less_known().await;
}

#[test]
fn the_production_tips_that_can_be_asserted() {
    checks::production_tips();
}
