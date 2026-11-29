//! Every self-check of the recipe, one test each. Each check panics when something is wrong and returns the lines the
//! demo binary prints; the tests also look at a number or two in those lines.

use egraph_equality_saturation::checks;

#[test]
fn every_rule_is_sound() {
    assert!(checks::test_rules_sound().contains("16 rewrite rules"));
}

#[test]
fn rebuild_matches_brute_force_congruence_closure() {
    assert!(checks::test_congruence().contains("300 random add/merge/rebuild sequences"));
}

#[test]
fn tree_extraction_matches_the_layered_oracle() {
    assert!(checks::test_extraction_oracle().contains("on 150 e-graphs"));
}

#[test]
fn greedy_dag_extraction_is_never_below_the_optimum() {
    let report = checks::test_dag_extraction();
    assert!(
        report.contains("300 e-graphs vs exhaustive optimum"),
        "{report}"
    );
    assert!(report.contains("greedy DAG picks"), "{report}");
}

#[test]
fn the_best_cost_does_not_depend_on_rule_order() {
    assert!(checks::test_order_independence().contains("identical best cost"));
}

#[test]
fn demo_arithmetic_simplifies_to_a_leaf() {
    assert_eq!(checks::demo_arithmetic().lines().count(), 4);
}

#[test]
fn demo_tensor_like_factors_out_the_matmul() {
    assert!(checks::demo_tensor_like().contains("(* a (+ b c))"));
}

#[test]
fn demo_horner_rediscovers_horners_rule() {
    assert!(checks::demo_horner().contains("(muls 2"));
}

#[test]
fn demo_explosion_is_held_down_by_the_backoff_scheduler() {
    assert!(checks::demo_explosion().contains("backoff scheduler"));
}

#[test]
fn random_terms_keep_their_meaning() {
    assert!(checks::test_semantics().contains("2000 random terms x 8 inputs agree"));
}
