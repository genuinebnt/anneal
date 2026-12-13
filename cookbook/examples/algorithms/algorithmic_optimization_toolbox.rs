//! RECIPE 888 (algorithms): algorithmic optimisation toolbox: naive vs optimised pairs with asserted operation counts (pairs, range adds, window max, meet in the middle).
//! LEVEL: advanced
//! Use in: any "it passes the small tests but times out" moment; choosing the right asymptotic idea before micro-tuning.   Run: cargo run --release --example algorithmic_optimization_toolbox
//! COMMON USES: query engines (sort+merge instead of nested loops, prefix sums for range aggregates), monitoring
//!   (sliding-window max/min), subset-sum and partition search by meet in the middle, and contest/interview problems.
//! Course: MIT 6.006 / 6.046 (amortised analysis, divide and conquer, DP), CMU 15-451 for randomised algorithms.
#![allow(dead_code)]
//!
//! WHAT: 12 sections of pairs (naive, optimised), in five files; this one holds sections 1 to 4. For each pair: (1) both are
//! run on seeded random inputs and must return the same answer; (2) both increment an explicit OPERATION COUNTER
//! (comparisons, cell updates, pointer moves, cache misses of a simulated cache); (3) the asymptotic gap is ASSERTED on the
//! counters, never on wall-clock time, so the asserts hold on any machine. The counts are printed so you can see O(n^2) vs
//! O(n log n) as actual numbers.
//! WHY: micro-optimisation (SIMD, unrolling; see `loop_optimization_ladder`) multiplies by a constant; the ideas here
//! change the exponent. The order of attack is: better algorithm, better data layout, then constant factors.
//! HOW: each section is one idea in ~20 lines. Ideas only described (not coded) are marked DESCRIBED:
//!   - SMAWK: row minima of a totally monotone matrix in O(n + m); generalises divide-and-conquer DP optimisation.
//!   - van Emde Boas layout: store a search tree recursively by halving height so any block size B is served at
//!     O(log_B n) misses without knowing B (cache-oblivious); section 12 shows the same trick on transposition.
//!   - HyperLogLog: approximate distinct counting in O(log log n) space; see the probabilistic data structure recipes.
//!
//! LIMITS: these are teaching versions. Sums and squares must fit in their integer types (nothing checks for overflow). The
//! pair count of the two-pointer version leaves out the sort.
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
//! Read: https://en.wikipedia.org/wiki/Amortized_analysis
//! TRY NEXT:
//!   - [S] In `sliding_max_deque`, change the pop condition from `<=` to `<`; which assert breaks and why does the answer stay correct on distinct values but the op bound move on equal values?

use std::collections::{HashMap, VecDeque};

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

// 1. O(n^2) pair counting -> sort + two pointers (or hashing) -------------------------------------------------
fn pairs_naive(a: &[i64], t: i64, ops: &mut u64) -> u64 {
    let mut c = 0;
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            *ops += 1;
            c += (a[i] + a[j] == t) as u64;
        }
    }
    c
}
fn pairs_two_pointers(a: &[i64], t: i64, ops: &mut u64) -> u64 {
    let mut s = a.to_vec();
    s.sort(); // O(n log n); the scan below is the part whose operations we count
    let (mut l, mut e, mut c) = (0usize, s.len(), 0u64); // right candidate is s[e - 1]
    while l + 1 < e {
        *ops += 1;
        let sum = s[l] + s[e - 1];
        if sum < t {
            l += 1;
        } else if sum > t {
            e -= 1;
        } else if s[l] == s[e - 1] {
            let m = (e - l) as u64;
            c += m * (m - 1) / 2; // every pair inside the equal block
            break;
        } else {
            let (lv, rv) = (s[l], s[e - 1]);
            let (mut lc, mut rc) = (0u64, 0u64);
            while s[l] == lv {
                l += 1;
                lc += 1;
                *ops += 1;
            }
            while s[e - 1] == rv {
                e -= 1;
                rc += 1;
                *ops += 1;
            }
            c += lc * rc;
        }
    }
    c
}
fn pairs_hash(a: &[i64], t: i64, ops: &mut u64) -> u64 {
    let mut seen: HashMap<i64, u64> = HashMap::new();
    let mut c = 0;
    for &x in a {
        *ops += 1;
        c += seen.get(&(t - x)).copied().unwrap_or(0);
        *seen.entry(x).or_default() += 1;
    }
    c
}

// 2. repeated range add -> difference array ---------------------------------------------------------------------
fn range_add_naive(n: usize, updates: &[(usize, usize, i64)], ops: &mut u64) -> Vec<i64> {
    let mut a = vec![0; n];
    for &(l, r, v) in updates {
        for x in &mut a[l..=r] {
            *x += v;
            *ops += 1;
        }
    }
    a
}
fn range_add_diff(n: usize, updates: &[(usize, usize, i64)], ops: &mut u64) -> Vec<i64> {
    let mut d = vec![0i64; n + 1];
    for &(l, r, v) in updates {
        d[l] += v;
        d[r + 1] -= v;
        *ops += 2;
    }
    let mut acc = 0;
    (0..n)
        .map(|i| {
            acc += d[i];
            *ops += 1;
            acc
        })
        .collect()
}

// 3. sliding window maximum -> monotonic deque -------------------------------------------------------------------
fn sliding_max_naive(a: &[i64], k: usize, ops: &mut u64) -> Vec<i64> {
    a.windows(k)
        .map(|w| {
            *ops += k as u64;
            *w.iter().max().unwrap()
        })
        .collect()
}
fn sliding_max_deque(a: &[i64], k: usize, ops: &mut u64) -> Vec<i64> {
    let mut dq: VecDeque<usize> = VecDeque::new(); // indices, values strictly decreasing from front to back
    let mut out = Vec::new();
    for i in 0..a.len() {
        while dq.back().is_some_and(|&j| a[j] <= a[i]) {
            dq.pop_back(); // j can never be a window maximum again: i is newer and at least as large
            *ops += 1;
        }
        dq.push_back(i);
        *ops += 1;
        if dq[0] + k <= i {
            dq.pop_front();
            *ops += 1;
        }
        if i + 1 >= k {
            out.push(a[dq[0]]);
        }
    }
    out
}

// 4. meet in the middle: count subsets with a given sum -----------------------------------------------------------
fn subsets_naive(a: &[i64], t: i64, ops: &mut u64) -> u64 {
    (0u32..1 << a.len())
        .filter(|&m| {
            *ops += 1;
            (0..a.len())
                .filter(|&i| m >> i & 1 == 1)
                .map(|i| a[i])
                .sum::<i64>()
                == t
        })
        .count() as u64
}
fn all_sums(a: &[i64], ops: &mut u64) -> Vec<i64> {
    let mut s = vec![0];
    for &x in a {
        let n = s.len();
        for i in 0..n {
            s.push(s[i] + x);
            *ops += 1;
        }
    }
    s
}
fn subsets_mitm(a: &[i64], t: i64, ops: &mut u64) -> u64 {
    let (l, r) = a.split_at(a.len() / 2);
    let (sl, sr) = (all_sums(l, ops), all_sums(r, ops));
    let mut m: HashMap<i64, u64> = HashMap::new();
    for &x in &sr {
        *m.entry(x).or_default() += 1;
    }
    sl.iter()
        .map(|&x| {
            *ops += 1;
            m.get(&(t - x)).copied().unwrap_or(0)
        })
        .sum()
}

fn main() {
    let mut r = Rng(0x888_FEED_BEEF);
    println!("algorithmic optimisation toolbox (op counts, never timings, are asserted)");

    println!("1. pair counting");
    let (mut cn, mut co, mut ch) = (0, 0, 0);
    for _ in 0..ROUNDS {
        let len = 5 + r.below(60) as usize;
        let a = vec_below(&mut r, len, 12);
        let t = r.below(24) as i64;
        let (x, y, z) = (
            pairs_naive(&a, t, &mut cn),
            pairs_two_pointers(&a, t, &mut co),
            pairs_hash(&a, t, &mut ch),
        );
        assert_eq!((x, y), (x, z), "hash vs naive");
        assert_eq!(x, y, "two pointers vs naive on {a:?} t={t}");
        assert!(ch as usize <= 65 * ROUNDS);
    }
    let big = vec_below(&mut r, 3000, 1_000_000);
    let (mut on, mut ot) = (0, 0);
    assert_eq!(
        pairs_naive(&big, 777_777, &mut on),
        pairs_two_pointers(&big, 777_777, &mut ot)
    );
    assert!(ot <= 2 * big.len() as u64 + 8 && on == 3000 * 2999 / 2);
    report("pairs (n=3000): nested / sorted 2-ptr", on, ot);

    println!("2. range add");
    for _ in 0..ROUNDS {
        let n = 1 + r.below(50) as usize;
        let ups: Vec<(usize, usize, i64)> = (0..r.below(30))
            .map(|_| {
                let l = r.below(n as u64) as usize;
                (
                    l,
                    l + r.below((n - l) as u64) as usize,
                    r.below(9) as i64 - 4,
                )
            })
            .collect();
        let (mut a, mut b) = (0, 0);
        assert_eq!(
            range_add_naive(n, &ups, &mut a),
            range_add_diff(n, &ups, &mut b)
        );
        assert_eq!(b, 2 * ups.len() as u64 + n as u64);
    }
    let ups: Vec<(usize, usize, i64)> = (0..2000)
        .map(|_| (r.below(1000) as usize, 1000 + r.below(9000) as usize, 1))
        .collect();
    let (mut a, mut b) = (0, 0);
    assert_eq!(
        range_add_naive(10_000, &ups, &mut a),
        range_add_diff(10_000, &ups, &mut b)
    );
    assert!(a > 50 * b);
    report("2000 range adds on n=10000", a, b);

    println!("3. sliding window max");
    for _ in 0..ROUNDS {
        let n = 1 + r.below(60) as usize;
        let a = vec_below(&mut r, n, 10);
        let k = 1 + r.below(n as u64) as usize;
        let (mut x, mut y) = (0, 0);
        assert_eq!(
            sliding_max_naive(&a, k, &mut x),
            sliding_max_deque(&a, k, &mut y)
        );
        assert!(
            y <= 3 * n as u64,
            "each index is pushed once, popped at most once: <= 2n (+1 front pops)"
        );
    }
    let a = vec_below(&mut r, 20_000, 1 << 30);
    let (mut x, mut y) = (0, 0);
    assert_eq!(
        sliding_max_naive(&a, 500, &mut x),
        sliding_max_deque(&a, 500, &mut y)
    );
    assert!(y <= 3 * 20_000);
    report("window max n=20000 k=500", x, y);

    println!("4. meet in the middle (subset sums)");
    for _ in 0..ROUNDS / 2 {
        let len = 2 + r.below(11) as usize;
        let a = vec_below(&mut r, len, 15);
        let t = r.below(40) as i64;
        let (mut x, mut y) = (0, 0);
        assert_eq!(subsets_naive(&a, t, &mut x), subsets_mitm(&a, t, &mut y));
    }
    let a = vec_below(&mut r, 20, 1000);
    let (mut x, mut y) = (0, 0);
    assert_eq!(
        subsets_naive(&a, 2500, &mut x),
        subsets_mitm(&a, 2500, &mut y)
    );
    assert!(y * 100 < x);
    report("n=20 subsets: 2^n vs 2*2^(n/2)", x, y);

    println!("all pair, range, window and meet-in-the-middle checks passed");
}
