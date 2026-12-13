//! Every check of the recipe, one test each. They live in `src/checks.rs`, because the binary runs them too and prints
//! what each one found.

use abd_register_simulation::checks;

#[test]
fn zero_on_the_tape_means_no_fault() {
    checks::zero_means_no_fault();
}

#[test]
fn one_seed_gives_one_run() {
    checks::one_seed_one_run();
}

#[test]
fn hashmap_order_breaks_the_replay() {
    checks::hash_order_breaks_replay();
}

#[test]
fn the_correct_register_is_linearizable_on_six_thousand_seeds() {
    checks::correct_register_is_linearizable();
}

#[test]
fn the_timestamp_reuse_regression_seeds_stay_linearizable() {
    checks::regression_seeds_stay_linearizable();
}

#[test]
fn every_planted_bug_is_found_replayed_and_shrunk() {
    checks::planted_bugs_are_found_and_shrunk();
}
