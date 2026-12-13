//! RECIPE 6054 (algorithms): sqrt decomposition and Mo's algorithm: range queries in O(sqrt n), offline query reordering, with asserted operation counts.
//! LEVEL: advanced
//! Use in: range queries with point updates when a segment tree is overkill; many offline range queries over a static array.   Run: cargo run --release --example algorithmic_optimization_toolbox_sqrt_and_mo
//! COMMON USES: range aggregates in query engines and analytics, offline "distinct values in a range" reports, contest problems.
#![allow(dead_code)]
//!
//! WHAT: section 5 of the optimisation toolbox. Sqrt decomposition cuts the array into blocks of about sqrt(n) and keeps one
//! sum per block, so a range sum touches at most 2*sqrt(n) single cells and sqrt(n) blocks. Mo's algorithm sorts the offline
//! queries by (block of left end, right end) and slides one window over them, so the window moves about q*B + n*(n/B) steps
//! in total instead of q*n.
//! Each section is a pair (naive, optimised). For each pair: (1) both are run on seeded random inputs and must return the
//! same answer; (2) both increment an explicit OPERATION COUNTER (comparisons, cell updates, pointer moves, cache
//! misses of a simulated cache); (3) the asymptotic gap is ASSERTED on the counters, never on wall-clock time, so the
//! asserts hold on any machine. The counts are printed so you can see O(n^2) vs O(n log n) as actual numbers.
//! The lead file of the set, algorithmic_optimization_toolbox.rs, says why these ideas come before micro-tuning.
//!
//! Mo's algorithm here keeps one counter for every value up to the largest one, so values must be small: a huge value
//! can overflow or exhaust memory. Compress the values first for real data.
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
//! Read: https://cp-algorithms.com/ (sections: sqrt decomposition, Mo's algorithm; page names checked only at the site root,
//!   so search there).
//! TRY NEXT:
//!   - [S] Predict how `mo_distinct` moves scale if you shuffle the query order instead of sorting by (block, right); then remove the sort and print the moves.
//!   - [M] Add a Fenwick tree version of the sqrt-decomposition range-sum and compare the counted ops per query for n = 1e3, 1e5.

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

// 5a. sqrt decomposition: point update, range sum --------------------------------------------------------------
struct Sqrt {
    a: Vec<i64>,
    blk: Vec<i64>,
    b: usize,
}
impl Sqrt {
    fn new(a: Vec<i64>) -> Self {
        let b = ((a.len() as f64).sqrt() as usize).max(1);
        let mut blk = vec![0; a.len().div_ceil(b)];
        for (i, &x) in a.iter().enumerate() {
            blk[i / b] += x;
        }
        Sqrt { a, blk, b }
    }
    fn update(&mut self, i: usize, v: i64) {
        self.blk[i / self.b] += v - self.a[i];
        self.a[i] = v;
    }
    /// sum of a[l..r): partial blocks element by element, full blocks via the summary: <= 2b + n/b ops.
    fn query(&self, l: usize, r: usize, ops: &mut u64) -> i64 {
        let mut s = 0;
        let mut i = l;
        while i < r {
            if i.is_multiple_of(self.b) && i + self.b <= r {
                s += self.blk[i / self.b];
                i += self.b;
            } else {
                s += self.a[i];
                i += 1;
            }
            *ops += 1;
        }
        s
    }
}

// 5b. Mo's algorithm: offline range-distinct-count --------------------------------------------------------------
fn distinct_naive(a: &[usize], qs: &[(usize, usize)], ops: &mut u64) -> Vec<usize> {
    qs.iter()
        .map(|&(l, r)| {
            let mut s = std::collections::HashSet::new();
            for &x in &a[l..=r] {
                s.insert(x);
                *ops += 1;
            }
            s.len()
        })
        .collect()
}
fn mo_distinct(a: &[usize], qs: &[(usize, usize)], moves: &mut u64) -> (Vec<usize>, usize) {
    let q = qs.len().max(1);
    let b = ((a.len() as f64 / (q as f64).sqrt()) as usize).max(1);
    let mut order: Vec<usize> = (0..qs.len()).collect();
    order.sort_by_key(|&i| (qs[i].0 / b, qs[i].1));
    // indexed by VALUE, so sized by the largest value, not by the length of `a`
    let mut cnt = vec![0usize; a.iter().max().map_or(0, |&m| m + 1)];
    let (mut cl, mut cr, mut distinct) = (0usize, 0usize, 0usize); // window is [cl, cr)
    let mut ans = vec![0; qs.len()];
    let add = |x: usize, cnt: &mut Vec<usize>, d: &mut usize| {
        cnt[x] += 1;
        *d += (cnt[x] == 1) as usize;
    };
    for i in order {
        let (l, r) = (qs[i].0, qs[i].1 + 1);
        while cl > l {
            cl -= 1;
            add(a[cl], &mut cnt, &mut distinct);
            *moves += 1;
        }
        while cr < r {
            add(a[cr], &mut cnt, &mut distinct);
            cr += 1;
            *moves += 1;
        }
        while cl < l {
            cnt[a[cl]] -= 1;
            distinct -= (cnt[a[cl]] == 0) as usize;
            cl += 1;
            *moves += 1;
        }
        while cr > r {
            cr -= 1;
            cnt[a[cr]] -= 1;
            distinct -= (cnt[a[cr]] == 0) as usize;
            *moves += 1;
        }
        ans[i] = distinct;
    }
    (ans, b)
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut r = Rng(0xde55_c4d3_3e42_ecac);
    println!("5. sqrt decomposition and Mo's algorithm");
    let n = 10_000;
    let base = vec_below(&mut r, n, 100);
    let mut sq = Sqrt::new(base.clone());
    let mut cur = base;
    let (mut qn, mut qs, mut worst) = (0u64, 0u64, 0u64);
    for _ in 0..2000 {
        if r.below(2) == 0 {
            let (i, v) = (r.below(n as u64) as usize, r.below(100) as i64);
            sq.update(i, v);
            cur[i] = v;
        } else {
            let (l, rr) = (r.below(n as u64) as usize, r.below(n as u64) as usize);
            let (l, rr) = (l.min(rr), l.max(rr) + 1);
            let mut o = 0;
            assert_eq!(sq.query(l, rr, &mut o), cur[l..rr].iter().sum::<i64>());
            qs += o;
            worst = worst.max(o);
            qn += (rr - l) as u64;
        }
    }
    assert!(
        worst <= 3 * 100 + 2,
        "per query <= 2*sqrt(n) partial + sqrt(n) blocks"
    );
    report("range sums n=10000 (sqrt blocks)", qn, qs);
    for _ in 0..ROUNDS / 3 {
        let n = 50 + r.below(250) as usize;
        let a: Vec<usize> = (0..n).map(|_| r.below(15) as usize).collect();
        let qs_: Vec<(usize, usize)> = (0..50 + r.below(250))
            .map(|_| {
                let x = r.below(n as u64) as usize;
                let y = r.below(n as u64) as usize;
                (x.min(y), x.max(y))
            })
            .collect();
        let (mut o1, mut mv) = (0, 0);
        let want = distinct_naive(&a, &qs_, &mut o1);
        let (got, b) = mo_distinct(&a, &qs_, &mut mv);
        assert_eq!(got, want);
        let q = qs_.len() as u64;
        assert!(
            mv <= 2 * q * b as u64 + (n as u64) * (n as u64 / b as u64 + 1) + n as u64,
            "Mo bound: q*B + n*(n/B)"
        );
    }
    let a: Vec<usize> = (0..20_000).map(|_| r.below(500) as usize).collect();
    let qq: Vec<(usize, usize)> = (0..20_000)
        .map(|_| {
            let x = r.below(20_000) as usize;
            let y = r.below(20_000) as usize;
            (x.min(y), x.max(y))
        })
        .collect();
    let (mut o1, mut mv) = (0, 0);
    assert_eq!(
        distinct_naive(&a, &qq, &mut o1),
        mo_distinct(&a, &qq, &mut mv).0
    );
    assert!(mv * 5 < o1);
    report("Mo distinct n=q=20000", o1, mv);

    // values larger than the array is long
    let (a, qs_) = ([100, 7, 100], [(0, 2), (1, 1)]);
    assert_eq!(
        mo_distinct(&a, &qs_, &mut 0).0,
        distinct_naive(&a, &qs_, &mut 0)
    );
    assert!(mo_distinct(&[], &[], &mut 0).0.is_empty());

    println!("all sqrt decomposition and Mo checks passed");
}
