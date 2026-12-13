//! RECIPE 6056 (algorithms): bitset subset sum, memoisation vs tabulation, and amortised analysis (two-stack queue, doubling, union-find) with asserted counts.
//! LEVEL: advanced
//! Use in: reachability DPs over small integers, recursive searches that repeat work, and proving a data structure is O(1) on average.   Run: cargo run --release --example algorithmic_optimization_toolbox_bitsets_memo_and_amortised
//! COMMON USES: subset-sum and partition checks with shift-or bitsets, knapsack DPs with one rolling row, queues built from
//!   two stacks, growable arrays, and union-find in graph and clustering code.
#![allow(dead_code)]
//!
//! WHAT: sections 7 to 9 of the optimisation toolbox. Section 7 packs 64 DP cells into one word, so a subset-sum step is a
//! shift and an OR. Section 8 compares plain recursion, memoisation and one-row tabulation of the 0/1 knapsack. Section 9
//! counts the work of a two-stack queue, a doubling array and union-find with and without path compression, and asserts
//! the amortised bounds.
//! Each section is a pair (naive, optimised). For each pair: (1) both are run on seeded random inputs and must return the
//! same answer; (2) both increment an explicit OPERATION COUNTER (comparisons, cell updates, pointer moves, cache
//! misses of a simulated cache); (3) the asymptotic gap is ASSERTED on the counters, never on wall-clock time, so the
//! asserts hold on any machine. The counts are printed so you can see O(n^2) vs O(n log n) as actual numbers.
//! The lead file of the set, algorithmic_optimization_toolbox.rs, says why these ideas come before micro-tuning.
//!
//! LIMITS: these are teaching versions. Sums and squares must fit in their integer types (nothing checks for overflow).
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

// 7. bitset acceleration: subset-sum reachability ---------------------------------------------------------------
fn subset_sum_bool(a: &[usize], cap: usize, ops: &mut u64) -> Vec<bool> {
    let mut dp = vec![false; cap + 1];
    dp[0] = true;
    for &w in a {
        for s in (w..=cap).rev() {
            *ops += 1;
            dp[s] |= dp[s - w];
        }
    }
    dp
}
fn shift_or(bits: &mut [u64], w: usize, ops: &mut u64) {
    let (ws, bs) = (w / 64, w % 64);
    for i in (ws..bits.len()).rev() {
        let mut v = bits[i - ws] << bs;
        if bs > 0 && i > ws {
            v |= bits[i - ws - 1] >> (64 - bs);
        }
        bits[i] |= v;
        *ops += 1; // one 64-bit word = 64 table cells
    }
}
fn subset_sum_bitset(a: &[usize], cap: usize, ops: &mut u64) -> Vec<bool> {
    let mut bits = vec![0u64; cap / 64 + 1];
    bits[0] = 1;
    for &w in a {
        shift_or(&mut bits, w, ops);
    }
    (0..=cap)
        .map(|s| bits[s / 64] >> (s % 64) & 1 == 1)
        .collect()
}

// 8. memoisation vs tabulation vs state compression: 0/1 knapsack value -------------------------------------------
fn knap_rec(i: usize, cap: usize, w: &[usize], v: &[i64], calls: &mut u64) -> i64 {
    *calls += 1;
    if i == w.len() {
        return 0;
    }
    let skip = knap_rec(i + 1, cap, w, v, calls);
    if w[i] <= cap {
        skip.max(v[i] + knap_rec(i + 1, cap - w[i], w, v, calls))
    } else {
        skip
    }
}
fn knap_memo(
    i: usize,
    cap: usize,
    w: &[usize],
    v: &[i64],
    memo: &mut HashMap<(usize, usize), i64>,
    calls: &mut u64,
) -> i64 {
    *calls += 1;
    if i == w.len() {
        return 0;
    }
    if let Some(&x) = memo.get(&(i, cap)) {
        return x;
    }
    let skip = knap_memo(i + 1, cap, w, v, memo, calls);
    let r = if w[i] <= cap {
        skip.max(v[i] + knap_memo(i + 1, cap - w[i], w, v, memo, calls))
    } else {
        skip
    };
    memo.insert((i, cap), r);
    r
}
/// Tabulation with the state compressed from n x (W+1) to one row: iterate capacity downwards so row i-1 is intact.
fn knap_1d(w: &[usize], v: &[i64], cap: usize) -> i64 {
    let mut dp = vec![0i64; cap + 1];
    for i in 0..w.len() {
        for c in (w[i]..=cap).rev() {
            dp[c] = dp[c].max(dp[c - w[i]] + v[i]);
        }
    }
    dp[cap]
}

// 9. amortised analysis: two-stack queue, doubling array, union-find -------------------------------------------
struct TwoStackQueue {
    inbox: Vec<u32>,
    outbox: Vec<u32>,
    moves: u64,
}
impl TwoStackQueue {
    fn push(&mut self, x: u32) {
        self.inbox.push(x);
    }
    fn pop(&mut self) -> Option<u32> {
        if self.outbox.is_empty() {
            while let Some(x) = self.inbox.pop() {
                self.outbox.push(x); // each element is moved at most once: total moves <= pushes
                self.moves += 1;
            }
        }
        self.outbox.pop()
    }
}
struct Dsu {
    p: Vec<usize>,
    sz: Vec<usize>,
    hops: u64,
    compress: bool,
    by_size: bool,
}
impl Dsu {
    fn new(n: usize, compress: bool, by_size: bool) -> Self {
        Dsu {
            p: (0..n).collect(),
            sz: vec![1; n],
            hops: 0,
            compress,
            by_size,
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        let mut root = x;
        while self.p[root] != root {
            root = self.p[root];
            self.hops += 1;
        }
        if self.compress {
            while self.p[x] != root {
                let nx = self.p[x];
                self.p[x] = root;
                x = nx;
            }
        }
        root
    }
    fn union(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if a == b {
            return;
        }
        if self.by_size && self.sz[a] < self.sz[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.p[b] = a;
        self.sz[a] += self.sz[b];
    }
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut r = Rng(0xdd68_06b7_304a_c508);
    println!("7. bitset subset-sum");
    for _ in 0..ROUNDS {
        let a: Vec<usize> = (0..1 + r.below(12))
            .map(|_| 1 + r.below(130) as usize)
            .collect();
        let cap = r.below(500) as usize;
        let (mut x, mut y) = (0, 0);
        assert_eq!(
            subset_sum_bool(&a, cap, &mut x),
            subset_sum_bitset(&a, cap, &mut y)
        );
    }
    let a: Vec<usize> = (0..200).map(|_| 1 + r.below(900) as usize).collect();
    let (mut x, mut y) = (0, 0);
    assert_eq!(
        subset_sum_bool(&a, 100_000, &mut x),
        subset_sum_bitset(&a, 100_000, &mut y)
    );
    assert!(y * 30 < x);
    report("subset sum 200 items cap 1e5", x, y);

    println!("8. memo / tabulation / state compression");
    let (mut tot_rec, mut tot_memo) = (0u64, 0u64);
    for _ in 0..ROUNDS {
        let n = 1 + r.below(13) as usize;
        let w: Vec<usize> = (0..n).map(|_| 1 + r.below(8) as usize).collect();
        let v = vec_below(&mut r, n, 50);
        let cap = r.below(30) as usize;
        let (mut c1, mut c2) = (0, 0);
        let a = knap_rec(0, cap, &w, &v, &mut c1);
        let b = knap_memo(0, cap, &w, &v, &mut HashMap::new(), &mut c2);
        assert_eq!((a, b), (a, knap_1d(&w, &v, cap)));
        assert_eq!(a, b);
        assert!(
            c2 <= 2 * (n as u64) * (cap as u64 + 1) + 1,
            "memo visits <= 2 calls per distinct state"
        );
        tot_rec += c1;
        tot_memo += c2;
    }
    assert!(tot_memo < tot_rec);
    report("knapsack recursion vs memo (n<=13)", tot_rec, tot_memo);
    let (w, v): (Vec<usize>, Vec<i64>) = (
        (0..20).map(|_| 1 + r.below(4) as usize).collect(),
        vec_below(&mut r, 20, 50),
    );
    let (mut c1, mut c2) = (0, 0);
    assert_eq!(
        knap_rec(0, 30, &w, &v, &mut c1),
        knap_memo(0, 30, &w, &v, &mut HashMap::new(), &mut c2)
    );
    report("knapsack n=20 cap=30", c1, c2);

    println!("9. amortised analysis");
    for _ in 0..ROUNDS {
        let mut q = TwoStackQueue {
            inbox: vec![],
            outbox: vec![],
            moves: 0,
        };
        let mut model = VecDeque::new();
        let mut pushes = 0u64;
        for i in 0..200 {
            if r.below(3) != 0 {
                q.push(i);
                model.push_back(i);
                pushes += 1;
            } else {
                assert_eq!(q.pop(), model.pop_front());
            }
        }
        assert!(
            q.moves <= pushes,
            "each element is moved inbox->outbox at most once"
        );
    }
    let mut vec_copies = 0u64;
    let (mut cap, mut len) = (1usize, 0usize);
    for _ in 0..100_000 {
        if len == cap {
            vec_copies += len as u64;
            cap *= 2;
        }
        len += 1;
    }
    assert!(
        vec_copies < 2 * len as u64,
        "doubling: total copies < 2n, i.e. O(1) amortised per push"
    );
    let n = 4000;
    let chain = |compress| {
        let mut d = Dsu::new(n, compress, false);
        for i in 0..n - 1 {
            d.p[i] = i + 1; // adversarial: one long path
        }
        for _ in 0..n {
            assert_eq!(d.find(0), n - 1);
        }
        d.hops
    };
    let (slow, fast) = (chain(false), chain(true));
    assert!(fast * 100 < slow);
    report("union-find: n finds on a path", slow, fast);
    for _ in 0..ROUNDS {
        let n = 2 + r.below(80) as usize;
        let mut d = Dsu::new(n, true, true);
        let mut label: Vec<usize> = (0..n).collect();
        let ops = 3 * n;
        for _ in 0..ops {
            let (a, b) = (r.below(n as u64) as usize, r.below(n as u64) as usize);
            d.union(a, b);
            let (la, lb) = (label[a], label[b]);
            label.iter_mut().for_each(|x| {
                if *x == lb {
                    *x = la
                }
            });
        }
        for a in 0..n {
            for b in 0..n {
                assert_eq!(d.find(a) == d.find(b), label[a] == label[b]);
            }
        }
    }

    println!("all bitset, memo and amortised checks passed");
}
