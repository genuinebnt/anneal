//! RECIPE 6055 (algorithms): DP speed-ups with asserted operation counts: divide-and-conquer optimisation, Knuth's optimisation and the convex hull trick.
//! LEVEL: advanced
//! Use in: a partition or merge DP that is right but one power of n too slow.   Run: cargo run --release --example algorithmic_optimization_toolbox_dp_speedups
//! COMMON USES: scheduling and partitioning DPs (split work into groups), optimal merge orders, line-container queries in
//!   cost models, and contest/interview problems.
#![allow(dead_code)]
//!
//! WHAT: section 6 of the optimisation toolbox, three ways to cut a power of n from a DP. 6a: when the best split point
//! moves right as i grows, divide and conquer finds a whole row in O(n log n). 6b: Knuth's optimisation bounds the split
//! of [i, j] between the splits of [i, j-1] and [i+1, j], so the interval DP drops from n^3 to n^2. 6c: the convex hull
//! trick keeps the candidate lines of dp[i] = min_j dp[j] + (h[i]-h[j])^2 + c in a deque, so each step is amortised O(1).
//! Each section is a pair (naive, optimised). For each pair: (1) both are run on seeded random inputs and must return the
//! same answer; (2) both increment an explicit OPERATION COUNTER (comparisons, cell updates, pointer moves, cache
//! misses of a simulated cache); (3) the asymptotic gap is ASSERTED on the counters, never on wall-clock time, so the
//! asserts hold on any machine. The counts are printed so you can see O(n^2) vs O(n log n) as actual numbers.
//! The lead file of the set, algorithmic_optimization_toolbox.rs, says why these ideas come before micro-tuning.
//!   - DESCRIBED: SMAWK finds the row minima of a totally monotone matrix in O(n + m); it generalises the divide-and-conquer
//!     optimisation.
//!
//! LIMITS: these are teaching versions. Sums and squares must fit in their integer types (nothing checks for overflow). The group-split and Knuth optimisations are only
//! valid for non-negative numbers, and the convex hull trick expects the heights in increasing order.
//!
//! THE SET: the twelve sections are split by topic, one file each. Sections keep their numbers, so "section 6" means that
//! section, in whichever file holds it:
//!   algorithmic_optimization_toolbox                              1 pair counting, 2 range add, 3 window max, 4 meet in the middle
//!   algorithmic_optimization_toolbox_sqrt_and_mo                  5 sqrt decomposition and Mo's algorithm
//!   algorithmic_optimization_toolbox_dp_speedups                  6 divide-and-conquer DP, Knuth, convex hull trick
//!   algorithmic_optimization_toolbox_bitsets_memo_and_amortised   7 bitset subset sum, 8 memo and tabulation, 9 amortised
//!   algorithmic_optimization_toolbox_randomised_search_and_cache  10 quickselect and reservoir, 11 A* and pruning, 12 transpose
//! Every file threads one seeded generator through its sections. Each file after the first starts it at a fixed state:
//! the one the earlier sections leave behind in the full run, so the printed numbers stay as they were before the split.
//!
//! Read: https://cp-algorithms.com/ (sections: convex hull trick, divide and conquer DP, Knuth optimisation; page names
//!   checked only at the site root, so search there).
//! TRY NEXT:
//!   - [A] PROJECT: combine with `kway_merge_family`: speed up `knuth_stones` style DPs by merging precomputed sorted runs, or use `k_smallest_pair_sums` to prune the meet-in-the-middle enumeration.

use std::collections::VecDeque;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn vec_below(r: &mut Rng, len: usize, m: u64) -> Vec<i64> {
    (0..len).map(|_| r.below(m) as i64).collect()
}

const ROUNDS: usize = 300;

fn report(name: &str, naive: u64, opt: u64) {
    println!(
        "  {name:<34} naive ops {naive:>12}   optimised ops {opt:>10}   gap x{:.1}",
        naive as f64 / opt.max(1) as f64
    );
}

// 6a. divide-and-conquer DP optimisation: split into g groups minimising the sum of squared group sums --------
#[allow(clippy::needless_range_loop)] // the loops follow the recurrence's indices
fn partition_naive(a: &[i64], g: usize, ops: &mut u64) -> i64 {
    let n = a.len();
    let pre: Vec<i64> = std::iter::once(0)
        .chain(a.iter().scan(0, |s, &x| {
            *s += x;
            Some(*s)
        }))
        .collect();
    let cost = |l: usize, r: usize| (pre[r] - pre[l]).pow(2);
    let mut prev: Vec<i64> = (0..=n)
        .map(|i| if i == 0 { 0 } else { cost(0, i) })
        .collect();
    for _ in 2..=g {
        let mut cur = vec![i64::MAX; n + 1];
        cur[0] = 0;
        for i in 1..=n {
            for j in 0..i {
                *ops += 1;
                cur[i] = cur[i].min(prev[j] + cost(j, i));
            }
        }
        prev = cur;
    }
    prev[n]
}
fn partition_dc(a: &[i64], g: usize, ops: &mut u64) -> i64 {
    let n = a.len();
    let pre: Vec<i64> = std::iter::once(0)
        .chain(a.iter().scan(0, |s, &x| {
            *s += x;
            Some(*s)
        }))
        .collect();
    let mut prev: Vec<i64> = (0..=n).map(|i| (pre[i]).pow(2)).collect();
    // opt(i) = best split point j for cur[i]; for convex (Monge) costs opt is monotone in i, so recurse on halves.
    #[allow(clippy::too_many_arguments)]
    fn solve(
        lo: usize,
        hi: usize,
        olo: usize,
        ohi: usize,
        prev: &[i64],
        cur: &mut [i64],
        pre: &[i64],
        ops: &mut u64,
    ) {
        if lo > hi {
            return;
        }
        let mid = (lo + hi) / 2;
        let (mut best, mut arg) = (i64::MAX, olo);
        for j in olo..=ohi.min(mid - 1) {
            *ops += 1;
            let v = prev[j] + (pre[mid] - pre[j]).pow(2);
            if v < best {
                best = v;
                arg = j;
            }
        }
        cur[mid] = best;
        if mid > lo {
            solve(lo, mid - 1, olo, arg, prev, cur, pre, ops);
        }
        solve(mid + 1, hi, arg, ohi, prev, cur, pre, ops);
    }
    for _ in 2..=g {
        let mut cur = vec![i64::MAX; n + 1];
        cur[0] = 0;
        if n >= 1 {
            solve(1, n, 0, n - 1, &prev, &mut cur, &pre, ops);
        }
        prev = cur;
    }
    prev[n]
}

// 6b. Knuth optimisation: merge adjacent piles at cost = total weight ---------------------------------------------
fn stones_cubic(w: &[i64], ops: &mut u64) -> i64 {
    let n = w.len();
    if n == 0 {
        return 0; // no piles, nothing to merge
    }
    let pre: Vec<i64> = std::iter::once(0)
        .chain(w.iter().scan(0, |s, &x| {
            *s += x;
            Some(*s)
        }))
        .collect();
    let mut dp = vec![vec![0i64; n]; n];
    for len in 2..=n {
        for i in 0..=n - len {
            let j = i + len - 1;
            dp[i][j] = (i..j)
                .map(|k| {
                    *ops += 1;
                    dp[i][k] + dp[k + 1][j]
                })
                .min()
                .unwrap()
                + pre[j + 1]
                - pre[i];
        }
    }
    dp[0][n - 1]
}
#[allow(clippy::needless_range_loop)] // the loops follow the recurrence's indices
fn stones_knuth(w: &[i64], ops: &mut u64) -> i64 {
    let n = w.len();
    if n == 0 {
        return 0; // no piles, nothing to merge
    }
    let pre: Vec<i64> = std::iter::once(0)
        .chain(w.iter().scan(0, |s, &x| {
            *s += x;
            Some(*s)
        }))
        .collect();
    let mut dp = vec![vec![0i64; n]; n];
    let mut opt = vec![vec![0usize; n]; n];
    for i in 0..n {
        opt[i][i] = i;
    }
    for len in 2..=n {
        for i in 0..=n - len {
            let j = i + len - 1;
            dp[i][j] = i64::MAX;
            // opt[i][j-1] <= opt[i][j] <= opt[i+1][j]: the telescoping sum of these ranges is O(n) per diagonal
            for k in opt[i][j - 1]..=opt[i + 1][j].min(j - 1) {
                *ops += 1;
                let v = dp[i][k] + dp[k + 1][j];
                if v < dp[i][j] {
                    dp[i][j] = v;
                    opt[i][j] = k;
                }
            }
            dp[i][j] += pre[j + 1] - pre[i];
        }
    }
    dp[0][n - 1]
}

// 6c. convex hull trick: dp[i] = min_j dp[j] + (h[i]-h[j])^2 + c, h increasing -----------------------------------
fn frog_naive(h: &[i64], c: i64, ops: &mut u64) -> i64 {
    let mut dp = vec![0i64; h.len()];
    for i in 1..h.len() {
        dp[i] = (0..i)
            .map(|j| {
                *ops += 1;
                dp[j] + (h[i] - h[j]).pow(2) + c
            })
            .min()
            .unwrap();
    }
    dp.last().copied().unwrap_or(0)
}
fn frog_cht(h: &[i64], c: i64, ops: &mut u64) -> i64 {
    // line_j(x) = m*x + b with m = -2h[j], b = dp[j] + h[j]^2; query x = h[i] increasing, slopes decreasing.
    let mut dp = vec![0i64; h.len()];
    let mut dq: VecDeque<(i128, i128)> = VecDeque::new();
    let Some(&first) = h.first() else {
        return 0;
    };
    dq.push_back((-2 * first as i128, (first as i128).pow(2)));
    for i in 1..h.len() {
        let x = h[i] as i128;
        while dq.len() >= 2 && dq[0].0 * x + dq[0].1 >= dq[1].0 * x + dq[1].1 {
            dq.pop_front();
            *ops += 1;
        }
        *ops += 1;
        dp[i] = (dq[0].0 * x + dq[0].1 + x * x + c as i128) as i64;
        let nl = (-2 * h[i] as i128, dp[i] as i128 + (h[i] as i128).pow(2));
        // pop the back line if it is never strictly best once nl exists (intersection comparison, cross-multiplied)
        while dq.len() >= 2 {
            let (l1, l2) = (dq[dq.len() - 2], dq[dq.len() - 1]);
            if (nl.1 - l1.1) * (l1.0 - l2.0) <= (l2.1 - l1.1) * (l1.0 - nl.0) {
                dq.pop_back();
                *ops += 1;
            } else {
                break;
            }
        }
        dq.push_back(nl);
    }
    *dp.last().unwrap()
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut r = Rng(0x5edc_6f5d_badc_4263);
    println!("6. DP optimisations");
    assert_eq!(
        (stones_cubic(&[], &mut 0), stones_knuth(&[], &mut 0)),
        (0, 0)
    );
    assert_eq!(
        (frog_naive(&[], 1, &mut 0), frog_cht(&[], 1, &mut 0)),
        (0, 0)
    );
    for _ in 0..ROUNDS / 2 {
        let n = 2 + r.below(14) as usize;
        let a = vec_below(&mut r, n, 20);
        let g = 1 + r.below(n as u64 / 2 + 1) as usize;
        let (mut x, mut y) = (0, 0);
        assert_eq!(
            partition_naive(&a, g, &mut x),
            partition_dc(&a, g, &mut y),
            "{a:?} g={g}"
        );
        let (mut s1, mut s2) = (0, 0);
        assert_eq!(stones_cubic(&a, &mut s1), stones_knuth(&a, &mut s2));
        let mut hs = vec_below(&mut r, n, 30);
        hs.sort();
        hs.dedup();
        if hs.len() > 1 {
            let (mut f1, mut f2) = (0, 0);
            let c = r.below(50) as i64;
            assert_eq!(frog_naive(&hs, c, &mut f1), frog_cht(&hs, c, &mut f2));
        }
    }
    let a = vec_below(&mut r, 600, 50);
    let (mut x, mut y) = (0, 0);
    assert_eq!(partition_naive(&a, 4, &mut x), partition_dc(&a, 4, &mut y));
    assert!(y * 10 < x);
    report("D&C opt: n=600, 4 groups", x, y);
    let a = vec_below(&mut r, 300, 100);
    let (mut x, mut y) = (0, 0);
    assert_eq!(stones_cubic(&a, &mut x), stones_knuth(&a, &mut y));
    assert!(y <= 3 * 300 * 300 && y * 10 < x);
    report("Knuth: n=300 stones (n^3 vs n^2)", x, y);
    let mut hs: Vec<i64> = (0..3000).map(|i| i * 3 + r.below(3) as i64).collect();
    hs.dedup();
    let (mut x, mut y) = (0, 0);
    assert_eq!(frog_naive(&hs, 100, &mut x), frog_cht(&hs, 100, &mut y));
    assert!(y <= 3 * hs.len() as u64 && y * 100 < x);
    report("convex hull trick n=3000", x, y);

    println!("all DP speed-up checks passed");
}
