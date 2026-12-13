//! Every scenario of the recipe, one test each. They live in `src/checks.rs`, because the binary runs them too and prints
//! what each one shows.

use raft_consensus::checks;

#[test]
fn the_annotated_timeline_elects_fails_over_catches_up_and_repairs_logs() {
    checks::annotated_timeline();
}

#[test]
fn five_hundred_chaos_schedules_stay_safe_and_live() {
    checks::chaos_schedules();
}

#[test]
fn the_checker_catches_a_voter_that_skips_the_up_to_date_check() {
    checks::broken_voter_is_caught();
}
