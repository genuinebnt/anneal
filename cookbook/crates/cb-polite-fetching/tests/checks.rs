//! Every check of the demo, one test each. Only the user agent check opens a socket, on this machine.

use polite_fetching::checks;

#[test]
fn robots_rules_choose_the_right_groups() {
    checks::robots_checks();
}

#[test]
fn the_matcher_agrees_with_a_plain_one_and_survives_hostile_files() {
    checks::random_robots_checks();
}

#[test]
fn retry_after_reads_seconds_and_dates() {
    checks::retry_after_checks();
}

#[test]
fn one_host_is_paced_backed_off_and_stopped() {
    checks::pace_checks();
}

#[test]
fn two_thousand_visits_stay_polite() {
    checks::simulated_visits();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_server_receives_the_user_agent_we_set() {
    checks::user_agent_check().await;
}
