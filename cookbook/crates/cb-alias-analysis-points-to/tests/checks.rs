//! Every self-check of the recipe, one test each. Each check seeds its own random programs, so each test stands alone
//! and gives the same numbers as the binary's report (only the timing column of the scaling table varies).

use alias_analysis_points_to::checks;

#[test]
fn steensgaard_unifies_where_andersen_keeps_targets_apart() {
    let text = checks::demo_unify();
    assert!(text.contains("alias(x0,x1)=false"), "{text}");
    assert!(text.contains("Steensgaard alias(x0,x1)=true"), "{text}");
}

#[test]
fn field_sensitivity_keeps_two_fields_of_one_box_apart() {
    let text = checks::demo_field();
    assert!(
        text.contains("field-sensitive=true: x3->{o1} x4->{o2}"),
        "{text}"
    );
}

#[test]
fn one_level_of_context_keeps_two_calls_of_id_apart() {
    let text = checks::demo_context();
    assert!(
        text.contains("k=1: x3->{o1} x4->{o2}  alias(x3,x4)=false"),
        "{text}"
    );
}

#[test]
fn strong_updates_forget_the_overwritten_target() {
    let text = checks::demo_strong();
    assert!(
        text.contains("flow-sensitive   pairs: {(1, 2), (1, 4), (2, 4)}"),
        "{text}"
    );
}

#[test]
fn every_analysis_is_sound_and_the_precision_order_holds() {
    let text = checks::precision_table();
    assert!(
        text.contains("Andersen k1 field-sens     may-alias pairs (sum over programs): 29132"),
        "{text}"
    );
    assert!(
        text.contains("flow-sensitive (end)       may-alias pairs (sum over programs): 1344"),
        "{text}"
    );
    assert!(
        text.contains("coarser than Andersen on 872/1500 programs"),
        "{text}"
    );
}

#[test]
fn difference_propagation_and_cycle_elimination_move_far_fewer_objects() {
    let text = checks::timing_table();
    // the counts are deterministic; the times are not, so only the counts are pinned
    let row = text
        .lines()
        .find(|l| l.trim_start().starts_with("900"))
        .unwrap();
    let cols: Vec<&str> = row.split_whitespace().collect();
    assert_eq!(cols[4], "4326044", "{row}");
    assert_eq!(cols[8], "24031938", "{row}");
    assert_eq!(&cols[cols.len() - 2..], ["8384", "8385"], "{row}");
}

#[test]
fn a_finer_analysis_frees_more_pairs_for_reordering() {
    let text = checks::reorder_table();
    assert!(
        text.contains("Steensgaard frees 372, Andersen frees 3018"),
        "{text}"
    );
}
