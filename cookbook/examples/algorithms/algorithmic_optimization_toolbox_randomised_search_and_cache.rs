//! RECIPE 6057 (algorithms): randomised selection and sampling, A* and pruning, and a cache-oblivious transpose, with asserted operation counts.
//! LEVEL: advanced
//! Use in: selection without sorting, uniform samples of a stream, path finding on a grid, and matrix code that is slow from cache misses.   Run: cargo run --release --example algorithmic_optimization_toolbox_randomised_search_and_cache
//! COMMON USES: randomised selection in analytics, reservoir sampling of logs, path finding (A*), primality checks by trial
//!   division, and cache-friendly matrix code.
#![allow(dead_code)]
//!
//! WHAT: sections 10 to 12 of the optimisation toolbox. Section 10 runs quickselect with a random pivot and with the first
//! element (quadratic on sorted input), and checks reservoir sampling is uniform. Section 11 counts BFS against A* with the
//! Manhattan heuristic, and trial division against the 6k+-1 rule. Section 12 transposes a matrix naively and recursively,
//! counting the misses of a simulated fully associative LRU cache.
//! Each section is a pair (naive, optimised). For each pair: (1) both are run on seeded random inputs and must return the
//! same answer; (2) both increment an explicit OPERATION COUNTER (comparisons, cell updates, pointer moves, cache
//! misses of a simulated cache); (3) the asymptotic gap is ASSERTED on the counters, never on wall-clock time, so the
//! asserts hold on any machine. The counts are printed so you can see O(n^2) vs O(n log n) as actual numbers.
//! The lead file of the set, algorithmic_optimization_toolbox.rs, says why these ideas come before micro-tuning.
//!   - DESCRIBED: van Emde Boas layout: store a search tree recursively by halving height so any block size B is served at
//!     O(log_B n) misses without knowing B (cache-oblivious); section 12 shows the same trick on transposition.
//!
//! LIMITS: these are teaching versions. Sums and squares must fit in their integer types (nothing checks for overflow). That includes `d * d` in `prime_6k` for n close to `u64::MAX`. A random pivot does NOT save
//! this quickselect from many equal values: its two-way partition then takes a quadratic number of comparisons (a three-way
//! partition avoids that).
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
//! Read: https://en.wikipedia.org/wiki/Cache-oblivious_algorithm
//! TRY NEXT:
//!   - [M] Port `astar_grid` to weighted cells (cost 1..9) with the Manhattan heuristic scaled by the minimum cost; find a grid where an inconsistent heuristic makes expansions exceed BFS-like Dijkstra.
//!   - [A] PROJECT: combine with `cache_locality` (perf chapter): replace the simulated LRU cache in section 12 by measured wall-clock on real arrays at n = 4096 and check the ranking agrees.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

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

// 10. randomised: quickselect with random vs first-element pivot; reservoir sampling ----------------------------
fn quickselect(a: &mut [i64], k: usize, random: bool, r: &mut Rng, cmps: &mut u64) -> i64 {
    let (mut lo, mut hi) = (0usize, a.len() - 1);
    loop {
        if lo == hi {
            return a[lo];
        }
        let p = if random {
            lo + r.below((hi - lo + 1) as u64) as usize
        } else {
            lo
        };
        a.swap(p, hi);
        let pivot = a[hi];
        let mut store = lo;
        for i in lo..hi {
            *cmps += 1;
            if a[i] < pivot {
                a.swap(i, store);
                store += 1;
            }
        }
        a.swap(store, hi);
        match k.cmp(&store) {
            std::cmp::Ordering::Equal => return a[store],
            std::cmp::Ordering::Less => hi = store - 1,
            std::cmp::Ordering::Greater => lo = store + 1,
        }
        if lo > hi {
            return a[k];
        }
    }
}
fn reservoir(n: usize, k: usize, r: &mut Rng) -> Vec<usize> {
    let mut res: Vec<usize> = (0..k.min(n)).collect(); // a sample never holds more than there is
    for i in k..n {
        let j = r.below(i as u64 + 1) as usize;
        if j < k {
            res[j] = i;
        }
    }
    res
}

// 11. pruning and A* ------------------------------------------------------------------------------------------
fn bfs_grid(g: &[Vec<bool>], s: (usize, usize), t: (usize, usize)) -> (Option<u32>, u64) {
    let (h, w) = (g.len(), g[0].len());
    let mut dist = vec![vec![u32::MAX; w]; h];
    dist[s.0][s.1] = 0;
    let mut q = VecDeque::from([s]);
    let mut exp = 0;
    while let Some((y, x)) = q.pop_front() {
        exp += 1;
        if (y, x) == t {
            return (Some(dist[y][x]), exp);
        }
        for (ny, nx) in nbrs(y, x, h, w) {
            if !g[ny][nx] && dist[ny][nx] == u32::MAX {
                dist[ny][nx] = dist[y][x] + 1;
                q.push_back((ny, nx));
            }
        }
    }
    (None, exp)
}
fn nbrs(y: usize, x: usize, h: usize, w: usize) -> impl Iterator<Item = (usize, usize)> {
    [
        (y.wrapping_sub(1), x),
        (y + 1, x),
        (y, x.wrapping_sub(1)),
        (y, x + 1),
    ]
    .into_iter()
    .filter(move |&(a, b)| a < h && b < w)
}
fn astar_grid(g: &[Vec<bool>], s: (usize, usize), t: (usize, usize)) -> (Option<u32>, u64) {
    let (h, w) = (g.len(), g[0].len());
    let man = |p: (usize, usize)| (p.0.abs_diff(t.0) + p.1.abs_diff(t.1)) as u32; // consistent for unit-cost 4-moves
    let mut best = vec![vec![u32::MAX; w]; h];
    let mut closed = vec![vec![false; w]; h];
    best[s.0][s.1] = 0;
    let mut pq = BinaryHeap::new();
    pq.push(Reverse((man(s), 0u32, s)));
    let mut exp = 0;
    while let Some(Reverse((_, gc, (y, x)))) = pq.pop() {
        if closed[y][x] {
            continue;
        }
        closed[y][x] = true;
        exp += 1;
        if (y, x) == t {
            return (Some(gc), exp);
        }
        for (ny, nx) in nbrs(y, x, h, w) {
            if !g[ny][nx] && gc + 1 < best[ny][nx] {
                best[ny][nx] = gc + 1;
                pq.push(Reverse((gc + 1 + man((ny, nx)), gc + 1, (ny, nx))));
            }
        }
    }
    (None, exp)
}
fn prime_naive(n: u64, ops: &mut u64) -> bool {
    n >= 2
        && (2..n).all(|d| {
            *ops += 1;
            !n.is_multiple_of(d)
        })
}
fn prime_6k(n: u64, ops: &mut u64) -> bool {
    if n < 4 {
        return n >= 2;
    }
    if n.is_multiple_of(2) || n.is_multiple_of(3) {
        return false;
    }
    let mut d = 5;
    while d * d <= n {
        *ops += 2;
        if n.is_multiple_of(d) || n.is_multiple_of(d + 2) {
            return false;
        } // early termination + sqrt bound + skip multiples of 2, 3
        d += 6;
    }
    true
}

// 12. cache-oblivious transpose vs naive, measured on a simulated fully associative LRU cache -------------------------
struct LruCache {
    lines: VecDeque<usize>,
    cap: usize,
    line_elems: usize,
    misses: u64,
}
impl LruCache {
    fn new(cap_lines: usize, line_elems: usize) -> Self {
        LruCache {
            lines: VecDeque::new(),
            cap: cap_lines,
            line_elems,
            misses: 0,
        }
    }
    fn touch(&mut self, addr: usize) {
        let l = addr / self.line_elems;
        if let Some(p) = self.lines.iter().position(|&x| x == l) {
            self.lines.remove(p);
        } else {
            self.misses += 1;
            if self.lines.len() == self.cap {
                self.lines.pop_back();
            }
        }
        self.lines.push_front(l);
    }
}
fn transpose_naive(src: &[i64], dst: &mut [i64], n: usize, c: &mut LruCache) {
    for i in 0..n {
        for j in 0..n {
            c.touch(i * n + j);
            c.touch(n * n + j * n + i);
            dst[j * n + i] = src[i * n + j];
        }
    }
}
/// Recursively split the larger dimension until the tile is tiny. At SOME depth a tile fits in cache whatever the
/// cache size is, and no code mentions the cache size: that is what "cache-oblivious" means.
fn transpose_rec(
    src: &[i64],
    dst: &mut [i64],
    n: usize,
    (r0, r1, c0, c1): (usize, usize, usize, usize),
    c: &mut LruCache,
) {
    let (h, w) = (r1 - r0, c1 - c0);
    if h <= 2 && w <= 2 {
        for i in r0..r1 {
            for j in c0..c1 {
                c.touch(i * n + j);
                c.touch(n * n + j * n + i);
                dst[j * n + i] = src[i * n + j];
            }
        }
    } else if h >= w {
        let m = r0 + h / 2;
        transpose_rec(src, dst, n, (r0, m, c0, c1), c);
        transpose_rec(src, dst, n, (m, r1, c0, c1), c);
    } else {
        let m = c0 + w / 2;
        transpose_rec(src, dst, n, (r0, r1, c0, m), c);
        transpose_rec(src, dst, n, (r0, r1, m, c1), c);
    }
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut r = Rng(0xc78b_2cbe_07d9_0654);
    println!("10. randomised algorithms");
    let n = 2000;
    let (mut tr, mut tf) = (0u64, 0u64);
    let trials = 100;
    for t in 0..trials {
        let mut a = vec_below(&mut r, n, 1_000_000);
        let k = r.below(n as u64) as usize;
        let mut sorted = a.clone();
        sorted.sort();
        let mut c = 0;
        assert_eq!(
            quickselect(&mut a, k, true, &mut r, &mut c),
            sorted[k],
            "trial {t}"
        );
        tr += c;
    }
    let mut sorted_input: Vec<i64> = (0..n as i64).collect();
    let mut c = 0;
    assert_eq!(
        quickselect(&mut sorted_input, n - 1, false, &mut r, &mut c),
        n as i64 - 1
    );
    tf += c;
    let mean = tr as f64 / trials as f64;
    assert!(
        mean < 3.6 * n as f64,
        "expected comparisons of random-pivot quickselect <= 2(1+ln2)n ~ 3.39n; got {mean}"
    );
    assert!(
        tf > (n as u64 * (n as u64 - 1)) / 2 - n as u64,
        "first-element pivot on sorted input is quadratic"
    );
    println!(
        "  quickselect n=2000: random pivot mean {mean:.0} comparisons ({:.2} n); first-pivot on sorted input {tf} ({:.0} n)",
        mean / n as f64,
        tf as f64 / n as f64
    );
    let (nn, kk, trials) = (10usize, 3usize, 30_000u64);
    let mut hits = vec![0u64; nn];
    for _ in 0..trials {
        for i in reservoir(nn, kk, &mut r) {
            hits[i] += 1;
        }
    }
    let expect = trials as f64 * kk as f64 / nn as f64;
    let sigma = (trials as f64 * 0.3 * 0.7).sqrt();
    for &h in &hits {
        assert!(
            (h as f64 - expect).abs() < 5.0 * sigma,
            "reservoir must be uniform: {hits:?}"
        );
    }
    println!(
        "  reservoir sampling k=3 of 10: counts {hits:?} (expect {expect:.0} +- {:.0})",
        5.0 * sigma
    );

    assert_eq!(reservoir(2, 5, &mut r), [0, 1]);
    assert!(reservoir(0, 3, &mut r).is_empty());

    println!("11. pruning: A* and early termination");
    let (mut sb, mut sa, mut solvable) = (0u64, 0u64, 0);
    for _ in 0..ROUNDS {
        let (h, w) = (4 + r.below(20) as usize, 4 + r.below(20) as usize);
        let mut g: Vec<Vec<bool>> = (0..h)
            .map(|_| (0..w).map(|_| r.below(100) < 22).collect())
            .collect();
        g[0][0] = false;
        g[h - 1][w - 1] = false;
        let (db, eb) = bfs_grid(&g, (0, 0), (h - 1, w - 1));
        let (da, ea) = astar_grid(&g, (0, 0), (h - 1, w - 1));
        assert_eq!(db, da, "A* with a consistent heuristic is optimal");
        if db.is_some() {
            assert!(
                ea <= eb,
                "A* never expands more than BFS here: {ea} vs {eb}"
            );
            solvable += 1;
        }
        sb += eb;
        sa += ea;
    }
    assert!(sa < sb, "over all grids the heuristic saves work");
    println!(
        "  grid search ({solvable} solvable of {ROUNDS}): BFS expansions {sb}, A* expansions {sa}"
    );
    let (mut a, mut b) = (0, 0);
    for n in 0..3000u64 {
        assert_eq!(prime_naive(n, &mut a), prime_6k(n, &mut b), "n={n}");
    }
    assert_eq!(prime_naive(1_000_003, &mut a), prime_6k(1_000_003, &mut b));
    assert!(a > 20 * b);
    report("primality test, n<3000 and 1000003", a, b);

    println!("12. cache-oblivious transpose (simulated LRU: 64 lines x 8 elements)");
    for n in [1usize, 2, 3, 7, 16, 33] {
        let src: Vec<i64> = (0..(n * n) as i64).collect();
        let (mut d1, mut d2) = (vec![0; n * n], vec![0; n * n]);
        let (mut c1, mut c2) = (LruCache::new(64, 8), LruCache::new(64, 8));
        transpose_naive(&src, &mut d1, n, &mut c1);
        transpose_rec(&src, &mut d2, n, (0, n, 0, n), &mut c2);
        assert_eq!(d1, d2);
        for i in 0..n {
            for j in 0..n {
                assert_eq!(d1[j * n + i], src[i * n + j]);
            }
        }
    }
    let n = 256;
    let src: Vec<i64> = (0..(n * n) as i64).collect();
    let (mut d1, mut d2) = (vec![0; n * n], vec![0; n * n]);
    let (mut c1, mut c2) = (LruCache::new(64, 8), LruCache::new(64, 8));
    transpose_naive(&src, &mut d1, n, &mut c1);
    transpose_rec(&src, &mut d2, n, (0, n, 0, n), &mut c2);
    assert_eq!(d1, d2);
    assert!(
        c2.misses * 2 < c1.misses,
        "recursive layout should miss far less"
    );
    report("transpose 256x256 cache misses", c1.misses, c2.misses);
    println!("all algorithmic_optimization_toolbox checks passed");
}
