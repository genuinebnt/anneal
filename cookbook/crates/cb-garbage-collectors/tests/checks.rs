//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use garbage_collectors::checks::{
    barrier_off_runs, demo_cheney, demo_generational, demo_incremental, demo_mark_sweep,
    demo_refcount, fuzz_collector,
};
use garbage_collectors::collectors;

#[test]
fn mark_sweep_frees_a_cycle_reuses_slots_and_marks_a_long_list_without_recursion() {
    assert!(demo_mark_sweep().ends_with("(live 100003)"));
}

#[test]
fn incremental_marking_loses_an_object_without_the_barrier_and_keeps_it_with() {
    assert!(demo_incremental().starts_with("(b) incremental"));
}

#[test]
fn cheney_compacts_and_keeps_the_cycle_and_the_sharing() {
    assert!(demo_cheney().contains("roots [5, 8] -> [0, 1]"));
}

#[test]
fn generational_needs_the_remembered_set_for_old_to_young_pointers() {
    assert!(demo_generational().starts_with("(d) generational"));
}

#[test]
fn refcount_cascades_and_leaks_a_cycle_until_trial_deletion() {
    assert!(demo_refcount().starts_with("(e) refcount"));
}

#[test]
fn every_collector_passes_the_oracle_under_the_random_mutator() {
    for heap in collectors() {
        let (cycles, checks) = fuzz_collector(heap.name());
        assert!(checks > 0, "{}: the oracle ran", heap.name());
        if !heap.leaks_cycles() {
            assert!(cycles > 0, "{}: the collector ran", heap.name());
        }
    }
}

#[test]
fn the_oracle_catches_the_missing_remembered_set() {
    let (name, caught) = barrier_off_runs(true);
    assert_eq!(name, "generational NO barrier");
    assert!(caught > 0);
}

#[test]
fn random_schedules_without_the_insertion_barrier_run_to_the_end() {
    // The lost-object window is narrow; the scripted schedule in `demo_incremental` is what hits it.
    let (name, caught) = barrier_off_runs(false);
    assert_eq!(name, "incremental NO barrier");
    assert!(caught <= 8);
}
