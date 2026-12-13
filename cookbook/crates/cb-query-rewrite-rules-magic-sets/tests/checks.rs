//! Every self-check of the recipe, one test each. The checks live in `src/checks.rs`, because the demo binary runs them
//! too before it prints its report.

use query_rewrite_rules_magic_sets::checks;

#[test]
fn every_demo_keeps_its_result_after_rewriting() {
    let demos = checks::rewrite_demos();
    assert_eq!(demos.len(), 9);
    assert!(
        demos[..8]
            .iter()
            .all(|d| d.passes > 0 && d.before != d.after)
    );
    let not_exists = &demos[8];
    assert_eq!(not_exists.passes, 0, "NOT EXISTS has no sound rewrite here");
    assert_eq!(not_exists.before, not_exists.after);
    assert_eq!(checks::demo_database(), (3, 3, 3));
}

#[test]
fn random_query_graphs_keep_their_results_and_every_rule_fires() {
    let demos = checks::rewrite_demos();
    let r = checks::random_queries();
    assert_eq!(r.queries, 1000);
    assert!(r.work_after <= r.work_before);
    let firings = checks::rule_firings(&demos, &r);
    assert_eq!(firings.len(), 12);
    assert!(firings.iter().all(|(_, _, n)| *n > 0));
}

#[test]
fn an_oscillating_rule_trips_the_termination_guard() {
    let (name, verdict) = checks::termination_guard();
    assert_eq!(name, "foreign-key join elimination (D is never read)");
    assert_eq!(
        verdict,
        Err("no fixpoint after 50 productive passes".to_string())
    );
}

#[test]
fn magic_sets_agree_with_full_evaluation_and_do_less_work() {
    let (full, magic) = checks::magic_sparse_demo();
    assert!(magic * 5 < full);
    let (sum_full, sum_magic) = checks::magic_random_graphs();
    assert!(sum_magic <= sum_full);
}

#[test]
fn the_magic_count_view_keeps_empty_groups() {
    let c = checks::magic_count_view();
    assert!(c.zeros > 0 && c.rows_magic <= c.rows_full);
}
