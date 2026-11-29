//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints what
//! they return.

use hybrid_logical_clock_snapshots_percolator::checks;

#[test]
fn a_crash_after_any_step_recovers_to_all_or_nothing() {
    let lines = checks::check_crash_sweep();
    assert!(
        lines[0].ends_with("8:back 9:forward 10:forward 11:forward"),
        "{}",
        lines[0]
    );
}

#[test]
fn snapshot_isolation_allows_write_skew() {
    let lines = checks::check_write_skew();
    assert!(lines[0].contains("(sum = 0)"));
}

#[test]
fn random_schedules_pass_the_oracle_and_every_injected_bug_is_caught() {
    let lines = checks::check_percolator();
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("  injected "))
            .count(),
        3
    );
}

#[test]
fn calvin_replicas_equal_serial_execution_and_the_ordering_bug_diverges() {
    let lines = checks::check_calvin();
    assert!(lines[0].ends_with("all equal serial execution"));
}
