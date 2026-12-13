//! Part 5: the two-way variants against the plain linear merge, and merge path's balance.

use super::{Counts, N, Rng};
use crate::kmerge::Tagged;
use crate::two_way::{
    diag_split, gallop_merge, linear_merge_count, merge_branchless, merge_path_parallel, merge_seq,
};

/// Part 5: galloping, branchless and merge path equal the linear merge; merge path is stable and balanced.
pub(super) fn two_way_variants(r: &mut Rng, counts: &mut Counts) {
    // Part 5: two-way variants.
    for round in 0..N {
        let mk = |r: &mut Rng| {
            let mut v: Vec<u32> = (0..r.below(40))
                .map(|_| r.below(if round % 3 == 0 { 3 } else { 500 }) as u32)
                .collect();
            v.sort();
            v
        };
        let (a, b) = (mk(r), mk(r));
        let (want, _) = linear_merge_count(&a, &b);
        assert_eq!(gallop_merge(&a, &b).0, want, "gallop");
        assert_eq!(merge_branchless(&a, &b), want, "branchless");
        for p in [1, 2, 3, 5, 8] {
            assert_eq!(merge_path_parallel(&a, &b, p), want, "merge path p={p}");
        }
        // stability of merge path: payloads must come out in the same order as the sequential stable merge
        let ta: Vec<Tagged> = a.iter().map(|&k| Tagged { key: k, tag: 0 }).collect();
        let tb: Vec<Tagged> = b.iter().map(|&k| Tagged { key: k, tag: 1 }).collect();
        let mut seq = vec![Tagged { key: 0, tag: 9 }; ta.len() + tb.len()];
        merge_seq(&ta, &tb, &mut seq);
        let par = merge_path_parallel(&ta, &tb, 4);
        assert!(
            seq.iter()
                .zip(&par)
                .all(|(x, y)| x.key == y.key && x.tag == y.tag)
        );
    }
    let a: Vec<u32> = (0..100_000).collect();
    let b: Vec<u32> = (100_000..200_000).collect();
    let (_, lin) = linear_merge_count(&a, &b);
    let (g, gal) = gallop_merge(&a, &b);
    assert!(g.windows(2).all(|w| w[0] <= w[1]));
    assert!(
        gal * 100 < lin,
        "galloping should need far fewer comparisons on block-shaped input"
    );
    let ai: Vec<u32> = (0..50_000).map(|x| x * 2).collect();
    let bi: Vec<u32> = (0..50_000).map(|x| x * 2 + 1).collect();
    let (_, lin2) = linear_merge_count(&ai, &bi);
    let (_, gal2) = gallop_merge(&ai, &bi);
    println!(
        "part 5: block-shaped input: linear {lin} vs galloping {gal} comparisons; interleaved: linear {lin2} vs galloping {gal2}"
    );
    // merge path balance: even when all of `a` precedes `b`, every thread gets n/p outputs
    counts.blocks = (lin, gal);
    counts.interleaved = (lin2, gal2);
    let cuts: Vec<usize> = (0..=4)
        .map(|t| diag_split(&a, &b, t * 200_000 / 4))
        .collect();
    assert_eq!(cuts, vec![0, 50_000, 100_000, 100_000, 100_000]);
    println!(
        "        merge path cuts for a<b, p=4: i = {cuts:?} (each thread merges exactly 50000 outputs)"
    );
}
