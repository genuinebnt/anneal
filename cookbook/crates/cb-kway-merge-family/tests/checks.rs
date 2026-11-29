//! Every self-check of the recipe. The checks live in `src/checks/`, because the binary runs them too and prints a line
//! per part. One seeded generator runs through the parts in order, so each test runs the parts up to its own.

use kway_merge_family::checks::{self, Counts};

#[test]
fn part1_heap_and_loser_tree_equal_the_oracle_and_the_loser_tree_compares_less() {
    let c = checks::run_through(1);
    assert!(c.loser <= c.heap && c.loser_k64 < c.heap_k64);
}

#[test]
fn part2_the_lazy_adapter_is_stable_and_merges_infinite_sources() {
    checks::run_through(2);
}

#[test]
fn part3_external_sort_lsm_compaction_and_linked_lists() {
    checks::run_through(3);
}

#[test]
fn part4_the_classics_equal_brute_force() {
    checks::run_through(4);
}

#[test]
fn part5_galloping_branchless_and_merge_path() {
    let c = checks::run_through(5);
    assert!(c.blocks.1 * 100 < c.blocks.0);
}

/// The binary's exact run: the comparison counts it prints.
#[test]
fn the_binary_run_prints_these_counts() {
    assert_eq!(
        checks::run(),
        Counts {
            heap: 87_661,
            loser: 77_332,
            heap_k64: 295_750,
            loser_k64: 191_889,
            blocks: (100_000, 39),
            interleaved: (99_999, 99_999),
        }
    );
}
