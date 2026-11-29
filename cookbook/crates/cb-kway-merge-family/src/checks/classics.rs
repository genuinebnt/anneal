//! Part 4: the interview classics, each against a brute-force answer.

use super::{N, Rng};
use crate::classics::{
    is_ugly, k_smallest_pair_sums, kth_in_matrix, median_of_arrays, nth_ugly, smallest_range,
    smallest_range_brute, top_k,
};

/// Part 4: smallest range, matrix k-th, pair sums, ugly numbers, top-k and the median of k arrays equal brute force.
pub(super) fn classics(r: &mut Rng) {
    // Part 4: classics.
    for round in 0..N {
        let k = 1 + r.below(5) as usize;
        let maxv = if round % 3 == 0 { 2 } else { 40 };
        let lists: Vec<Vec<i64>> = (0..k)
            .map(|_| {
                let mut v: Vec<i64> = (0..r.below(7)).map(|_| r.below(maxv) as i64).collect();
                v.sort();
                v
            })
            .collect();
        assert_eq!(
            smallest_range(&lists),
            smallest_range_brute(&lists),
            "{lists:?}"
        );

        let (rows, cols) = (1 + r.below(5) as usize, 1 + r.below(5) as usize);
        let m: Vec<Vec<i64>> = (0..rows)
            .map(|_| {
                let mut v: Vec<i64> = (0..cols).map(|_| r.below(30) as i64).collect();
                v.sort();
                v
            })
            .collect();
        let mut flat: Vec<i64> = m.iter().flatten().copied().collect();
        flat.sort();
        let kk = 1 + r.below(flat.len() as u64) as usize;
        assert_eq!(kth_in_matrix(&m, kk), flat[kk - 1]);

        let mk = |r: &mut Rng| {
            let mut v: Vec<i64> = (0..1 + r.below(6))
                .map(|_| r.below(20) as i64 - 5)
                .collect();
            v.sort();
            v
        };
        let (a, b) = (mk(r), mk(r));
        let kk = 1 + r.below(10) as usize;
        let mut sums: Vec<i64> = a
            .iter()
            .flat_map(|x| b.iter().map(move |y| x + y))
            .collect();
        sums.sort();
        sums.truncate(kk);
        assert_eq!(k_smallest_pair_sums(&a, &b, kk), sums);

        let stream: Vec<i64> = (0..r.below(30)).map(|_| r.below(15) as i64).collect();
        let kk = r.below(8) as usize;
        let mut want = stream.clone();
        want.sort_by(|x, y| y.cmp(x));
        want.truncate(kk);
        assert_eq!(top_k(stream.into_iter(), kk), want);

        let arrs: Vec<Vec<i64>> = (0..1 + r.below(5))
            .map(|_| {
                let mut v: Vec<i64> = (0..r.below(6)).map(|_| r.below(21) as i64 - 10).collect();
                v.sort();
                v
            })
            .collect();
        let mut all: Vec<i64> = arrs.iter().flatten().copied().collect();
        if !all.is_empty() {
            all.sort();
            assert_eq!(
                median_of_arrays(&arrs),
                (all[(all.len() - 1) / 2], all[all.len() / 2])
            );
        }
    }
    for primes in [&[2u64, 3, 5][..], &[2, 7, 13, 19], &[3, 5]] {
        let mut want = Vec::new();
        let mut x = 1;
        while want.len() < 60 {
            if is_ugly(x, primes) {
                want.push(x);
            }
            x += 1;
        }
        for (i, &w) in want.iter().enumerate() {
            assert_eq!(nth_ugly(i + 1, primes), w);
        }
    }
    println!(
        "part 4: smallest range, matrix k-th, pair sums, ugly numbers, top-k, median of k arrays: ok ({N} rounds)"
    );
}
