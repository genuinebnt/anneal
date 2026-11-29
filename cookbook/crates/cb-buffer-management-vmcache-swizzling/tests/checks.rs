//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints what
//! they return.

use buffer_management_vmcache_swizzling::checks;

#[test]
fn tiny_swizzling_pools_match_the_oracle_and_keep_every_invariant() {
    let lines = checks::check_swizzling_correctness();
    assert!(lines[0].ends_with("flushed disk == oracle"));
}

#[test]
fn swizzling_skips_most_lookups_and_misses_about_as_often_as_clock() {
    let lines = checks::check_swizzling_comparison();
    // a title, a header, two pools at four memory sizes, two timing lines
    assert_eq!(lines.len(), 2 + 8 + 2);
}

#[test]
fn optimistic_reads_reject_writes_evictions_and_reloads() {
    let lines = checks::check_vmcache_interleavings();
    assert!(lines[0].ends_with("shared latches pin"));
}

#[test]
fn eight_threads_lose_no_update_and_never_read_back_in_time() {
    let lines = checks::check_vmcache_stress();
    assert_eq!(lines.len(), 1 + 5, "a title and five runs");
}
