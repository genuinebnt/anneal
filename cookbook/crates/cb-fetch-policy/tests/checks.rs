//! Every check of the demo, one test each. They need no outside network: the servers run on this machine and the
//! resolver is a fake, so the tests can run side by side.

use std::path::Path;

use fetch_policy::checks;

#[test]
fn the_address_text_is_judged_before_and_after_parsing() {
    checks::address_text_checks();
}

#[test]
fn random_hostile_text_never_passes_with_other_parts() {
    checks::random_address_checks();
}

#[test]
fn the_public_rule_agrees_with_a_table_of_blocks() {
    checks::public_address_checks();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_bad_address_refuses_the_whole_answer() {
    checks::lookup_checks().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_client_connects_only_to_the_checked_addresses() {
    checks::pinning_checks().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_that_changes_after_the_check_is_not_followed() {
    checks::rebinding_checks().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_redirect_is_checked_again() {
    checks::redirect_checks().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_status_encoding_and_time_are_limited() {
    checks::limit_checks().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_proxy_in_the_environment_is_ignored() {
    // The child process is the demo binary, started with `proxy-child <port>`. Its name is the package's name, so
    // the path is built from that name: a copy of the crate under another name finds its own binary.
    let exe = env!(concat!("CARGO_BIN_EXE_", env!("CARGO_PKG_NAME")));
    checks::proxy_checks(Path::new(exe)).await;
}
