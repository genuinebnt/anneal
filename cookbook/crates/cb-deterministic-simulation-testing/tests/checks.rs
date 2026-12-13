//! Every check of the recipe, one test each. They live in `src/checks.rs`, because the binary runs them too and prints
//! what each one found.

use deterministic_simulation_testing::checks;

#[test]
fn one_seed_replays_byte_for_byte() {
    checks::determinism();
}

#[test]
fn the_correct_system_passes_two_thousand_seeds() {
    checks::correct_system_survives();
}

#[test]
fn every_call_and_reply_in_the_history_has_its_own_event_number() {
    checks::history_stamps_are_unique();
}

#[test]
fn both_injected_bugs_are_found_replayed_and_shrunk_to_a_minimal_plan() {
    checks::injected_bugs_are_found_replayed_and_shrunk();
}
