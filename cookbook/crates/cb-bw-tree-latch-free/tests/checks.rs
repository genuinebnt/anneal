//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints each tree's report.

use bw_tree_latch_free::checks;

#[test]
fn sequential_operations_match_a_btreemap() {
    checks::sequential_differential();
}

#[test]
fn chains_and_pages_stay_bounded_when_every_optional_consolidation_loses() {
    checks::starved_consolidators_stay_bounded();
}

#[test]
fn a_helper_finishes_the_root_split_a_stalled_splitter_left_half_done() {
    checks::stalled_splitter_is_helped();
}

#[test]
fn eight_threads_on_disjoint_keys_match_their_models() {
    checks::disjoint_concurrent();
}

#[test]
fn eight_threads_on_shared_hot_keys_are_linearizable_and_leak_nothing() {
    checks::overlapping_linearizable();
}
