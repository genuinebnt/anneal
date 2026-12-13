//! The public API, used the way a reader would use it: merge sorted lists, compact LSM levels, answer a classic.

use std::cmp::Ordering;

use kway_merge_family::{
    external_sort, gallop_merge, heap_merge, kmerge, loser_tree_merge, lsm_compact,
    merge_path_parallel, nth_ugly, smallest_range,
};

#[test]
fn heap_and_loser_tree_merge_three_lists() {
    let lists = vec![vec![1, 4, 7], vec![], vec![2, 2, 9], vec![3]];
    let (h, hc) = heap_merge(&lists);
    let (l, lc) = loser_tree_merge(&lists);
    assert_eq!(h, vec![1, 2, 2, 3, 4, 7, 9]);
    assert_eq!(l, h);
    assert!(lc <= hc, "loser tree {lc} vs heap {hc}");
}

/// Equal keys from different sources: ordered by key only, so only the tie-break can tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rec {
    key: u32,
    source: char,
}
impl PartialOrd for Rec {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Rec {
    fn cmp(&self, o: &Self) -> Ordering {
        self.key.cmp(&o.key)
    }
}

#[test]
fn kmerge_keeps_equal_keys_in_source_order() {
    let r = |key, source| Rec { key, source };
    let a = vec![r(1, 'a'), r(5, 'a')];
    let b = vec![r(1, 'b'), r(5, 'b')];
    let got: Vec<char> = kmerge([a.into_iter(), b.into_iter()])
        .map(|x| x.source)
        .collect();
    assert_eq!(got, vec!['a', 'b', 'a', 'b']);
}

#[test]
fn kmerge_is_lazy_enough_for_infinite_sources() {
    let evens = (0u64..).map(|x| 2 * x);
    let odds = (0u64..).map(|x| 2 * x + 1);
    let first: Vec<u64> = kmerge([
        Box::new(evens) as Box<dyn Iterator<Item = u64>>,
        Box::new(odds),
    ])
    .take(5)
    .collect();
    assert_eq!(first, vec![0, 1, 2, 3, 4]);
}

#[test]
fn lsm_compaction_newest_wins_and_tombstones_go_at_the_bottom() {
    let levels = vec![
        vec![(1, None), (2, Some(20))],
        vec![(1, Some(10)), (3, Some(3))],
    ];
    assert_eq!(
        lsm_compact(&levels, false),
        vec![(1, None), (2, Some(20)), (3, Some(3))]
    );
    assert_eq!(
        lsm_compact(&levels, true),
        vec![(2, Some(20)), (3, Some(3))]
    );
}

#[test]
fn external_sort_with_fan_in_two_takes_ceil_log2_passes() {
    let runs = vec![vec![5, 9], vec![1], vec![3, 4], vec![0, 8], vec![2]];
    let (sorted, passes, _io) = external_sort(runs, 2, 2);
    assert_eq!(sorted, vec![0, 1, 2, 3, 4, 5, 8, 9]);
    assert_eq!(passes, 3, "5 runs -> 3 -> 2 -> 1");
}

#[test]
fn the_classics() {
    let lists = vec![
        vec![4, 10, 15, 24, 26],
        vec![0, 9, 12, 20],
        vec![5, 18, 22, 30],
    ];
    assert_eq!(smallest_range(&lists), Some((20, 24)));
    assert_eq!(nth_ugly(10, &[2, 3, 5]), 12, "1 2 3 4 5 6 8 9 10 12");
}

#[test]
fn galloping_skips_whole_blocks_and_merge_path_matches_one_thread() {
    let a: Vec<u32> = (0..1000).collect();
    let b: Vec<u32> = (1000..2000).collect();
    let (merged, comparisons) = gallop_merge(&a, &b);
    assert_eq!(merged, (0..2000).collect::<Vec<_>>());
    assert!(comparisons < 50, "{comparisons}");
    assert_eq!(merge_path_parallel(&a, &b, 3), merged);
}
