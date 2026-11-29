//! Every self-check of the recipe, one test each. The binary runs the same functions in this order and prints what
//! they return; each one panics with the scenario or the seed if a property breaks.

use crdt_block_editor_notion_like::checks;

#[test]
fn the_peritext_examples_render_the_same_on_both_replicas() {
    let r = checks::peritext_scenarios();
    assert!(
        r.contains("Peritext essay examples 1, 2, 3, 4, 6, 8, 9"),
        "{r}"
    );
}

#[test]
fn concurrent_moves_stay_acyclic_and_single_parent() {
    let r = checks::move_scenarios();
    assert!(r.contains("1 move skipped"), "{r}");
    assert!(r.contains("a later insert fits between them"), "{r}");
}

#[test]
fn block_level_undo_and_redo() {
    assert!(checks::undo_scenario().contains("undo/redo of move, kind change and delete OK"));
}

#[test]
fn split_and_merge_keep_marks_children_and_the_documented_outcomes() {
    let r = checks::split_merge_scenarios();
    assert!(r.contains("\"ab\\ncd\\ncd\\n\""), "{r}");
}

#[test]
fn random_schedules_converge() {
    // out-of-order arrivals do happen, so some moves are undone and redone
    assert!(checks::convergence(2000) > 0);
}

#[test]
fn the_offline_session_converges_with_every_edit() {
    let r = checks::session();
    assert!(r.contains("**Book**"), "{r}");
    assert!(r.contains("[flights](https://example.com/flights)"), "{r}");
}
