//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. Each prints its section of the report (captured here) and panics with a message when something is wrong.

use logging_schemes_group_commit::checks;

#[test]
fn logical_logging_needs_resolved_values_and_is_not_idempotent() {
    checks::logical_hazards();
}

#[test]
fn a_fuzzy_checkpoint_redoes_from_the_oldest_dirty_page() {
    checks::checkpoint_points_demo();
}

#[test]
fn logical_is_smaller_than_physiological_is_smaller_than_physical() {
    checks::size_and_time();
}

#[test]
fn every_scheme_recovers_exactly_the_durable_commits_after_any_crash() {
    checks::crash_tests();
}

#[test]
fn asynchronous_commit_loses_a_suffix_of_acknowledged_commits() {
    checks::async_commit_demo();
}

#[test]
fn group_commit_batches_fsyncs() {
    checks::group_commit_demo();
}

#[test]
fn every_acknowledged_commit_survives_an_injected_device_crash() {
    checks::crash_injection();
}

#[test]
fn the_log_ring_keeps_every_record_intact_under_eight_writers() {
    checks::ring_demo();
}
