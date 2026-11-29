//! Parts 1 and 2: the heap against the loser tree on the same inputs, then the lazy adapter's stability and laziness.

use super::{Counts, N, Rng, gen_lists, oracle};
use crate::heap_and_loser_tree::{heap_merge, loser_tree_merge};
use crate::kmerge::{Tagged, kmerge};

/// Part 1: both merges equal the oracle, and the loser tree never needs more comparisons than the heap.
pub(super) fn heap_vs_loser_tree(r: &mut Rng, counts: &mut Counts) {
    // Part 1: heap vs loser tree.
    let (mut sum_heap, mut sum_loser) = (0u64, 0u64);
    for round in 0..N {
        let lists = gen_lists(r, round);
        let want = oracle(&lists);
        let (h, hc) = heap_merge(&lists);
        let (l, lc) = loser_tree_merge(&lists);
        assert_eq!(h, want, "heap merge");
        assert_eq!(l, want, "loser tree merge");
        sum_heap += hc;
        sum_loser += lc;
    }
    assert!(
        sum_loser <= sum_heap,
        "loser tree {sum_loser} should not exceed heap {sum_heap}"
    );
    println!(
        "part 1: {N} instances: comparisons heap = {sum_heap}, loser tree = {sum_loser} (ratio {:.2})",
        sum_heap as f64 / sum_loser as f64
    );
    // one large instance shows the log k vs 2 log k gap clearly
    let big: Vec<Vec<u32>> = (0..64)
        .map(|_| {
            let mut v: Vec<u32> = (0..500).map(|_| r.below(1 << 20) as u32).collect();
            v.sort();
            v
        })
        .collect();
    let ((hb, hc), (lb, lc)) = (heap_merge(&big), loser_tree_merge(&big));
    assert_eq!(hb, lb);
    assert!(lc < hc);
    println!(
        "        k=64, 32000 keys: heap {hc} vs loser tree {lc} comparisons ({:.2} vs {:.2} per output)",
        hc as f64 / 32000.0,
        lc as f64 / 32000.0
    );
    (counts.heap, counts.loser) = (sum_heap, sum_loser);
    (counts.heap_k64, counts.loser_k64) = (hc, lc);
}

/// Part 2: the lazy adapter is stable on ties by source index, and lazy enough to merge infinite sources.
pub(super) fn lazy_adapter(r: &mut Rng) {
    // Part 2: lazy adapter, stability, laziness.
    for round in 0..N {
        let lists = gen_lists(r, round);
        let tagged: Vec<Vec<Tagged>> = lists
            .iter()
            .enumerate()
            .map(|(i, l)| {
                l.iter()
                    .map(|&k| Tagged {
                        key: k,
                        tag: i as u32,
                    })
                    .collect()
            })
            .collect();
        let got: Vec<(u32, u32)> = kmerge(tagged.iter().map(|l| l.iter().copied()))
            .map(|t| (t.key, t.tag))
            .collect();
        let mut want: Vec<(u32, u32)> = tagged.iter().flatten().map(|t| (t.key, t.tag)).collect();
        want.sort_by_key(|x| x.0); // std sort is stable: concatenation order = source order
        assert_eq!(got, want, "stable on ties by source index");
    }
    let mut lazy = kmerge((0..3).map(|s| (0..).map(move |x| x * 3 + s as u64))); // infinite sources!
    let first: Vec<u64> = lazy.by_ref().take(7).collect();
    assert_eq!(first, vec![0, 1, 2, 3, 4, 5, 6]);
    println!("part 2: stable lazy KMerge ok; merged 3 infinite iterators: {first:?}");
}
