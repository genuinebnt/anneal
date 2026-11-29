//! Every self-check of the capstone, one test each. The demo's sections assert too, so each section is a test here;
//! the verification of section 7 lives in `src/checks/`.

use query_optimizer::{checks, demo};

#[test]
fn statistics_cover_every_column_of_the_shop() {
    let text = demo::statistics(&demo::shop());
    assert_eq!(text.lines().count(), 15, "{text}");
}

#[test]
fn estimates_are_close_on_uniform_data_and_far_off_on_correlated_data() {
    let (_, q_corr) = demo::estimation(&demo::shop());
    assert!(
        q_corr > 10.0,
        "the independence assumption must visibly fail"
    );
}

#[test]
fn rewrite_rules_push_filters_down_and_extract_joins() {
    let text = demo::rewrite_rules(&demo::shop());
    let after = text.split("after").nth(1).unwrap();
    assert!(
        !after.contains("Cross"),
        "every cross product became a join:\n{text}"
    );
}

#[test]
fn selective_predicates_use_the_index_and_unselective_ones_scan() {
    let text = demo::access_paths(&demo::shop());
    assert!(text.contains("-> IndexScan") && text.contains("-> SeqScan"));
}

#[test]
fn hash_joins_build_on_the_smaller_side_and_merge_joins_reuse_index_order() {
    let text = demo::join_algorithms(&demo::shop());
    assert!(text.contains("0 sorts"), "{text}");
}

#[test]
fn bushy_left_deep_and_greedy_plans_return_the_same_rows() {
    let text = demo::join_ordering(&demo::shop());
    assert!(text.contains("EXPLAIN (optimised)"));
}

#[test]
fn the_dp_finds_the_brute_force_minimum() {
    assert_eq!(checks::dp_matches_brute_force(), 80);
}

#[test]
fn optimised_plans_return_what_the_naive_plans_return() {
    let d = checks::optimised_matches_naive();
    assert!(d.nonempty > 0);
    assert!(d.max_ratio <= 1.0 + 1e-9);
}

#[test]
fn greedy_is_never_cheaper_than_the_dp() {
    let g = checks::greedy_never_beats_dp();
    assert_eq!(g.total, 20);
    assert!(g.mean_ratio >= 1.0 - 1e-9);
}

#[test]
fn regressions_stay_fixed() {
    checks::regressions();
}
