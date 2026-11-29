//! Every section of the demo's checks, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too and prints their reports and transcripts. They are the same checks in the same words.
//!
//! The flows build on each other (section 4, flow 2, checks that login replaced the session of section 3, flow 1), so
//! each flow test starts a fresh server and runs every section up to its own. A broken section fails its own test and every test after it.

use cookies_sessions_csrf::checks::{jar_rules_demo, run_through, session_and_signing_demo};

#[test]
fn s1_the_jar_follows_the_rfc_6265_rules_and_samesite() {
    jar_rules_demo();
}

#[test]
fn s2_sessions_time_out_and_rotate_and_signed_values_detect_tampering() {
    session_and_signing_demo();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s3_the_first_visit_sets_an_anonymous_session_and_signed_prefs() {
    run_through(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s4_login_rotates_the_session_id() {
    run_through(4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s5_a_state_changing_request_needs_the_csrf_token() {
    run_through(5).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s6_idle_and_absolute_timeouts_end_the_session() {
    run_through(6).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s7_logout_kills_the_session_on_the_server_too() {
    run_through(7).await;
}
