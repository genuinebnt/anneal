//! Part 3: external-sort passes and their IO counts, LSM compaction against its oracle, and k sorted linked lists.

use super::{N, Rng, gen_lists, oracle};
use crate::applications::{
    Kv, external_sort, from_list, lsm_compact, lsm_oracle, merge_k_lists, merge_pass, to_list,
};

/// Part 3a: external merge sort reads and writes every block once per pass, in ceil(log_F runs) passes.
pub(super) fn external_sort_passes(r: &mut Rng) {
    // Part 3a: external sort passes and IO counts.
    for round in 0..N {
        let nruns = 1 + r.below(12) as usize;
        let b = 1 + r.below(6) as usize;
        let fan_in = 2 + r.below(4) as usize;
        let runs: Vec<Vec<u32>> = (0..nruns)
            .map(|_| {
                let mut v: Vec<u32> = (0..r.below(30))
                    .map(|_| r.below(if round % 2 == 0 { 100 } else { 2 }) as u32)
                    .collect();
                v.sort();
                v
            })
            .collect();
        let want = oracle(&runs);
        let (got, passes, io) = external_sort(runs.clone(), fan_in, b);
        assert_eq!(got, want);
        let (mut left, mut expect_passes) = (nruns, 0);
        while left > 1 {
            left = left.div_ceil(fan_in);
            expect_passes += 1;
        }
        assert_eq!(passes, expect_passes, "passes = ceil(log_F runs)");
        if nruns > 1 {
            let (_, rd, wr) = merge_pass(&runs, fan_in, b);
            let exp_rd: u64 = runs.iter().map(|x| x.len().div_ceil(b) as u64).sum();
            assert_eq!(
                rd, exp_rd,
                "every block of every run is read exactly once per pass"
            );
            let exp_wr: u64 = runs
                .chunks(fan_in)
                .map(|g| g.iter().map(|x| x.len()).sum::<usize>().div_ceil(b) as u64)
                .sum();
            assert_eq!(wr, exp_wr);
            assert!(io >= rd + wr);
        }
    }
    println!(
        "part 3a: external merge sort: block reads/writes match ceil(len/B), passes = ceil(log_F runs)"
    );
}

/// Part 3b: LSM compaction equals its oracle; newest wins, tombstones survive above the bottom level.
pub(super) fn lsm_compaction(r: &mut Rng) {
    // Part 3b: LSM compaction.
    for round in 0..N {
        let nlev = 1 + r.below(5) as usize;
        let levels: Vec<Vec<Kv>> = (0..nlev)
            .map(|lv| {
                let mut m: std::collections::BTreeMap<u32, Option<u32>> = Default::default();
                for _ in 0..r.below(10) {
                    let k = r.below(12) as u32;
                    m.insert(
                        k,
                        if r.below(4) == 0 {
                            None
                        } else {
                            Some((lv * 100) as u32 + r.below(100) as u32)
                        },
                    );
                }
                m.into_iter().collect()
            })
            .collect();
        for bottom in [false, true] {
            assert_eq!(
                lsm_compact(&levels, bottom),
                lsm_oracle(&levels, bottom),
                "round {round} bottom={bottom}"
            );
        }
    }
    let levels = vec![
        vec![(1, None), (3, Some(30))],
        vec![(1, Some(10)), (2, Some(20))],
        vec![(2, Some(2)), (4, Some(4))],
    ];
    assert_eq!(
        lsm_compact(&levels, true),
        vec![(2, Some(20)), (3, Some(30)), (4, Some(4))]
    );
    assert_eq!(
        lsm_compact(&levels, false),
        vec![(1, None), (2, Some(20)), (3, Some(30)), (4, Some(4))]
    );
    println!(
        "part 3b: LSM compaction: newest wins; tombstone kept above the bottom level, dropped at the bottom"
    );
}

/// Part 3c: k sorted linked lists merged by pairwise rounds equal the oracle.
pub(super) fn linked_lists(r: &mut Rng) {
    // Part 3c: linked lists.
    for round in 0..N {
        let lists = gen_lists(r, round);
        let merged = merge_k_lists(lists.iter().map(|l| to_list(l)).collect());
        assert_eq!(from_list(&merged), oracle(&lists));
    }
    println!("part 3c: k sorted linked lists merged by pairwise rounds: ok");
}
