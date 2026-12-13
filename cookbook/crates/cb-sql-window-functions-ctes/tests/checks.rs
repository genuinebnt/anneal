//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints what
//! they return.

use sql_window_functions_ctes::checks;

#[test]
fn the_demo_shows_ranks_and_the_last_value_gotcha() {
    let lines = checks::check_window_demo();
    assert!(lines[5].ends_with("<- last PEER, not last row"));
}

#[test]
fn the_fast_window_operator_equals_the_naive_one_on_random_tables() {
    let lines = checks::check_window_random();
    assert!(lines[0].ends_with("(84000 comparisons)"));
}

#[test]
fn the_segment_tree_answers_a_sliding_min_like_a_rescan() {
    let lines = checks::check_window_speed();
    assert!(lines[1].contains("checksum 57411838983386"));
}

#[test]
fn materialised_and_inlined_ctes_agree_and_differ_in_scans() {
    let lines = checks::check_cte();
    assert!(lines[0].ends_with("base-table scans 100 (materialised) vs 200 (inlined)"));
}

#[test]
fn recursive_ctes_match_three_oracles_and_union_all_cycles_are_caught() {
    let lines = checks::check_recursive_cte();
    assert!(lines.last().unwrap().starts_with("cycle with UNION ALL:"));
}

#[test]
fn lateral_and_decorrelation_match_their_reformulations() {
    let lines = checks::check_lateral();
    assert!(lines[0].starts_with("LATERAL top-2 per customer == ROW_NUMBER formulation"));
}

#[test]
fn the_rollup_demo_prints_every_subtotal() {
    let lines = checks::check_grouping_demo();
    assert_eq!(lines.len(), 1 + 6, "a title and six groups");
}

#[test]
fn one_pass_grouping_sets_equal_per_set_rescans() {
    let lines = checks::check_grouping_random();
    assert!(
        lines[0].starts_with("ROLLUP/CUBE/GROUPING SETS: one-pass derivation == per-set rescans")
    );
}
