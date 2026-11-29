//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use cascades_memo_optimizer::checks;

#[test]
fn the_demo_query_is_optimised_with_a_sort_order() {
    let d = checks::demo();
    assert!(d.explain.contains("MergeJoin") || d.explain.contains("Sort"));
    assert_eq!(d.clique_memo.lines().count(), 7, "a 3-clique has 7 groups");
}

#[test]
fn memo_sizes_match_the_closed_forms() {
    let rows = checks::counts_and_closed_forms();
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| r.costed_pruned <= r.costed_full));
}

#[test]
fn random_queries_are_optimal_correct_and_pruned() {
    let r = checks::random_queries();
    assert!(r.costed_pruned < r.costed_full);
    assert!(r.merges > 0 && r.sorts > 0);
}

#[test]
fn the_sort_enforcer_appears_only_when_no_index_gives_the_order() {
    let i = checks::interesting_orders();
    assert_eq!(i.plans.len(), 3);
    assert!(i.plans[2].1.contains("<- enforcer"));
    assert!(!i.plans[1].1.contains("Sort"));
}
