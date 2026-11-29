//! Every self-check of the recipe, one test each. The binary runs the same functions in this order and prints what
//! they return; each one panics with the engine and the seed if a property breaks.

use crdt_fugue_text_editor::checks;

#[test]
fn the_treap_agrees_with_a_vec_oracle() {
    assert!(checks::treap_vs_vec_oracle().contains("4000 random ops OK"));
}

#[test]
fn local_editing_never_walks_the_whole_document() {
    assert!(checks::local_edits_do_not_scan().contains("0 full-document walks"));
}

#[test]
fn fugue_converges_on_random_schedules() {
    assert!(checks::fugue_convergence(2000) > 0);
}

#[test]
fn yata_converges_on_random_schedules() {
    assert!(checks::yata_convergence(2000) > 0);
}

#[test]
fn runs_typed_into_one_gap_stay_contiguous() {
    let r = checks::interleaving();
    assert!(r.contains("Fugue  forward   0  backward   0"), "{r}");
}

#[test]
fn cursors_and_selections_follow_their_text() {
    let r = checks::cursor_stability();
    assert!(r.contains("selections hug their text"), "{r}");
}

#[test]
fn undo_and_redo_on_both_engines() {
    assert!(checks::undo_redo().contains("OK on both engines"));
}

#[test]
fn the_diff_adapter_is_minimal_on_both_engines() {
    let r = checks::diff_adapter();
    assert!(
        r.contains("Fugue: 500 random string pairs") && r.contains("YATA: 500"),
        "{r}"
    );
}

#[test]
fn run_length_encoding_shrinks_typing_bursts() {
    assert!(checks::overhead_report().contains("run-length"));
}
