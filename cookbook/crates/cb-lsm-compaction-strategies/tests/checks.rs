//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints their tables. The three checks that read the finished runs build the whole matrix first.

use lsm_compaction_strategies::checks;

#[test]
fn bloom_false_positive_rate_and_monkey_allocation() {
    checks::check_bloom_and_monkey();
}

#[test]
fn every_policy_matches_the_model_on_every_workload() {
    let reports = checks::run_matrix();
    assert_eq!(reports.len(), 4, "four workloads");
    assert!(
        reports.iter().all(|row| row.len() == 4),
        "four policies each"
    );
}

#[test]
fn leveled_writes_more_and_stores_less_than_tiered() {
    checks::check_tradeoffs(&checks::run_matrix());
}

#[test]
fn bloom_filters_cut_absent_key_reads_and_monkey_cuts_more() {
    checks::check_filters(&mut checks::run_matrix());
}

#[test]
fn tombstones_go_only_at_the_bottom() {
    checks::check_tombstones(&mut checks::run_matrix());
}

#[test]
fn fifo_with_a_ttl_expires_whole_tables() {
    checks::check_fifo_ttl();
}
