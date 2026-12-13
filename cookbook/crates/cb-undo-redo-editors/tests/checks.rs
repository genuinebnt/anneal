//! Every self-check of the old single file, one test each. The checks live in `src/checks/`, because the binary runs
//! them too and prints what they found.

use undo_redo_editors::checks;

#[test]
fn an_edit_to_a_persistent_rope_shares_all_but_the_split_leaf() {
    checks::demo_sharing();
}

#[test]
fn the_undo_tree_keeps_both_branches_reachable() {
    checks::demo_tree_branching();
}

#[test]
fn typing_a_word_is_one_undo_step_in_every_design() {
    checks::typing_is_one_undo_step();
}

#[test]
fn every_design_equals_the_model_on_20000_random_histories() {
    checks::property_tests();
}

#[test]
fn the_undo_tree_never_loses_a_state() {
    checks::tree_never_loses_states();
}

#[test]
fn memento_pays_the_whole_document_and_sharing_beats_copies() {
    checks::memory_report();
}
