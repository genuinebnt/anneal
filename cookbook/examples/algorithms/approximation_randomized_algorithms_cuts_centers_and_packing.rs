//! RECIPE 6051 (algorithms): max-cut by local search, k-center by farthest-first, the knapsack FPTAS and LPT load balancing, with their ratios asserted.
//! LEVEL: advanced
//! Use in: clustering and facility placement, splitting work across machines, packing under a budget, any NP-hard optimisation where a guaranteed factor is enough.   Run: cargo run --release --example approximation_randomized_algorithms_cuts_centers_and_packing
//! COMMON USES: list scheduling and LPT in job schedulers, Gonzalez k-center for picking cluster seeds and replica sites, the knapsack FPTAS for budgeted selection, local search for graph partitioning.
#![allow(dead_code)]
//!
//! WHAT: sections 4 to 7 of the approximation set. Each routine is paired with a brute-force optimum on tiny instances,
//! and the ratio is ASSERTED on random instances (never timings):
//!   - max-cut: a uniformly random side per vertex cuts m/2 edges in expectation; local search (flip a vertex while it improves)
//!     ends with every vertex having at least half its edges cut, hence cut >= m/2 >= OPT/2.
//!   - k-center, Gonzalez farthest-first traversal: radius <= 2*OPT (a pigeonhole argument on k+1 chosen points).
//!   - knapsack FPTAS: scale values by K = eps*vmax/n, exact DP on the scaled values, result >= (1-eps)*OPT, running time
//!     polynomial in n and 1/eps (this is the textbook way to trade accuracy for time on a weakly NP-hard problem).
//!   - load balancing, LPT (sort jobs descending, assign to least loaded machine): <= (4/3 - 1/(3m))*OPT (Graham 1969).
//!
//! The lead file of the set, approximation_randomized_algorithms.rs, explains what a rho-approximation is and why exact
//! optima on tiny instances are the way to assert one.
//!
//! THE SET: the approximation and randomised sections are split by topic, one file each. Sections keep their numbers, so
//! "section 3" means that section, in whichever file holds it:
//!   approximation_randomized_algorithms                             1 vertex cover, 2 set cover
//!   approximation_randomized_algorithms_metric_tsp                  3 metric TSP: MST doubling and Christofides-lite
//!   approximation_randomized_algorithms_cuts_centers_and_packing    4 max-cut, 5 k-center, 6 knapsack FPTAS, 7 LPT
//!   approximation_randomized_algorithms_karger_and_quicksort        8 Karger min cut, 9 randomised quicksort and quickselect
//!   approximation_randomized_algorithms_miller_rabin_and_freivalds  10 Miller-Rabin, 11 Freivalds
//! The lead file explains what a rho-approximation is; part 2 (sections 8 to 11) opens in the Karger file, which explains
//! Las Vegas and Monte Carlo.
//!
//! Read: https://en.wikipedia.org/wiki/Approximation_algorithm
//! TRY NEXT:
//!   - [M] Real-world port: use `gonzalez` to choose k replica sites among 200 random points on a plane, and compare its radius to a
//!     swap-based local search; which wins, and by how much on clustered data?
//!   - [A] PROJECT: combine this recipe with `amortized_analysis_online_algorithms` and `sorting_searching`: build an online job
//!     scheduler benchmark where `lpt` is the offline benchmark and greedy list scheduling is the online algorithm; measure the
//!     ratio between them on random and adversarial job sequences, and sort the jobs with the quickselect/median pivot from
//!     approximation_randomized_algorithms_karger_and_quicksort.

// ---------------------------------------------------------------------------------------------------------------------
// Seeded randomness.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, p: f64) -> bool {
        ((self.next() >> 11) as f64 / (1u64 << 53) as f64) < p
    }
}

type Edge = (usize, usize);

fn random_graph(rng: &mut Rng, n: usize, p: f64) -> Vec<Edge> {
    let mut e = vec![];
    for a in 0..n {
        for b in a + 1..n {
            if rng.chance(p) {
                e.push((a, b));
            }
        }
    }
    e
}

type Pt = (f64, f64);
fn dist(a: Pt, b: Pt) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------------------------------------------------
// 4. Max-cut: random assignment and local search.
// ---------------------------------------------------------------------------------------------------------------------
fn cut_size(edges: &[Edge], side: &[bool]) -> usize {
    edges.iter().filter(|&&(a, b)| side[a] != side[b]).count()
}

fn local_search_cut(n: usize, edges: &[Edge], side: &mut [bool]) -> usize {
    loop {
        let mut improved = false;
        for v in 0..n {
            // flipping v changes cut by (same-side neighbours) - (cross neighbours)
            let (mut same, mut cross) = (0i32, 0i32);
            for &(a, b) in edges {
                let other = if a == v {
                    b
                } else if b == v {
                    a
                } else {
                    continue;
                };
                if side[other] == side[v] {
                    same += 1
                } else {
                    cross += 1
                }
            }
            if same > cross {
                side[v] = !side[v];
                improved = true;
            }
        }
        if !improved {
            return cut_size(edges, side);
        }
    }
}

fn max_cut_opt(n: usize, edges: &[Edge]) -> usize {
    (0u32..1 << n)
        .map(|m| {
            edges
                .iter()
                .filter(|&&(a, b)| (m >> a ^ m >> b) & 1 == 1)
                .count()
        })
        .max()
        .unwrap()
}

fn max_cut_demo() {
    let mut rng = Rng::new(4);
    let (mut rand_total, mut m_total, mut worst_local) = (0usize, 0usize, 1f64);
    for _ in 0..1500 {
        let n = 2 + rng.below(9);
        let edges = random_graph(&mut rng, n, 0.5);
        let m = edges.len();
        let opt = max_cut_opt(n, &edges);
        let mut side: Vec<bool> = (0..n).map(|_| rng.chance(0.5)).collect();
        rand_total += cut_size(&edges, &side);
        m_total += m;
        let local = local_search_cut(n, &edges, &mut side);
        assert!(
            2 * local >= m,
            "local optimum must cut at least half of the edges"
        );
        assert!(2 * local >= opt && local <= opt);
        if opt > 0 {
            worst_local = worst_local.min(local as f64 / opt as f64);
        }
    }
    let frac = rand_total as f64 / m_total as f64;
    assert!(
        (frac - 0.5).abs() < 0.02,
        "random cut fraction {frac} should be ~1/2"
    );
    println!(
        "max-cut: random assignment cuts {frac:.3} of edges (expect 0.5); local search worst local/OPT {worst_local:.2} (bound 0.5)"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 5. k-center: Gonzalez farthest-first, 2-approximation.
// ---------------------------------------------------------------------------------------------------------------------
fn radius(p: &[Pt], centers: &[usize]) -> f64 {
    p.iter()
        .map(|&q| {
            centers
                .iter()
                .map(|&c| dist(q, p[c]))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

fn gonzalez(p: &[Pt], k: usize) -> Vec<usize> {
    let mut centers = vec![0];
    while centers.len() < k {
        // the point farthest from its nearest center becomes the next center
        let far = (0..p.len())
            .max_by(|&a, &b| {
                let da = centers
                    .iter()
                    .map(|&c| dist(p[a], p[c]))
                    .fold(f64::INFINITY, f64::min);
                let db = centers
                    .iter()
                    .map(|&c| dist(p[b], p[c]))
                    .fold(f64::INFINITY, f64::min);
                da.total_cmp(&db)
            })
            .unwrap();
        centers.push(far);
    }
    centers
}

fn k_center_opt(p: &[Pt], k: usize) -> f64 {
    (1u32..1 << p.len())
        .filter(|m| m.count_ones() as usize == k)
        .map(|m| {
            radius(
                p,
                &(0..p.len())
                    .filter(|&i| m >> i & 1 == 1)
                    .collect::<Vec<_>>(),
            )
        })
        .fold(f64::INFINITY, f64::min)
}

fn k_center_demo() {
    let mut rng = Rng::new(5);
    let mut worst = 0f64;
    for _ in 0..1500 {
        let n = 3 + rng.below(8);
        let k = 1 + rng.below(3.min(n - 1));
        let p: Vec<Pt> = (0..n)
            .map(|_| (rng.below(100) as f64, rng.below(100) as f64))
            .collect();
        let g = radius(&p, &gonzalez(&p, k));
        let opt = k_center_opt(&p, k);
        assert!(g <= 2.0 * opt + 1e-9, "gonzalez radius {g} > 2*{opt}");
        if opt > 0.0 {
            worst = worst.max(g / opt);
        }
    }
    println!("k-center (Gonzalez): worst radius ratio {worst:.3} (bound 2)");
}

// ---------------------------------------------------------------------------------------------------------------------
// 6. Knapsack: exact DP and the FPTAS.
// ---------------------------------------------------------------------------------------------------------------------
fn knapsack_exact(items: &[(u64, u64)], cap: u64) -> u64 {
    let mut dp = vec![0u64; cap as usize + 1];
    for &(v, w) in items {
        for c in (w as usize..=cap as usize).rev() {
            dp[c] = dp[c].max(dp[c - w as usize] + v);
        }
    }
    dp[cap as usize]
}

/// Returns the TRUE value of the chosen set. Values are scaled down by K = eps*vmax/n, so the DP table has
/// at most n^2/eps entries instead of depending on the magnitude of the values.
fn knapsack_fptas(items: &[(u64, u64)], cap: u64, eps: f64) -> u64 {
    let fit: Vec<usize> = (0..items.len()).filter(|&i| items[i].1 <= cap).collect();
    if fit.is_empty() {
        return 0;
    }
    let n = fit.len() as f64;
    let vmax = fit.iter().map(|&i| items[i].0).max().unwrap() as f64;
    let k = eps * vmax / n;
    let scaled: Vec<usize> = fit
        .iter()
        .map(|&i| (items[i].0 as f64 / k).floor() as usize)
        .collect();
    let total: usize = scaled.iter().sum();
    // dp[s] = (minimum weight to reach scaled value s, the chosen subset as a bit mask)
    let mut dp: Vec<Option<(u64, u32)>> = vec![None; total + 1];
    dp[0] = Some((0, 0));
    for (j, &i) in fit.iter().enumerate() {
        for s in (scaled[j]..=total).rev() {
            if let Some((w, mask)) = dp[s - scaled[j]] {
                let cand = (w + items[i].1, mask | 1 << j);
                if cand.0 <= cap && dp[s].is_none_or(|(w0, _)| cand.0 < w0) {
                    dp[s] = Some(cand);
                }
            }
        }
    }
    let (_, mask) = dp.iter().rev().flatten().next().copied().unwrap();
    (0..fit.len())
        .filter(|&j| mask >> j & 1 == 1)
        .map(|j| items[fit[j]].0)
        .sum()
}

fn knapsack_demo() {
    let mut rng = Rng::new(6);
    let mut worst = [1f64; 3];
    for _ in 0..1500 {
        let n = 1 + rng.below(10);
        let items: Vec<(u64, u64)> = (0..n)
            .map(|_| (1 + rng.below(1000) as u64, 1 + rng.below(20) as u64))
            .collect();
        let cap = 5 + rng.below(60) as u64;
        let opt = knapsack_exact(&items, cap);
        for (slot, eps) in [0.5, 0.25, 0.1].into_iter().enumerate() {
            let v = knapsack_fptas(&items, cap, eps);
            assert!(v <= opt, "FPTAS value cannot exceed OPT");
            assert!(
                v as f64 >= (1.0 - eps) * opt as f64 - 1e-9,
                "eps={eps}: {v} < (1-eps)*{opt}"
            );
            if opt > 0 {
                worst[slot] = worst[slot].min(v as f64 / opt as f64);
            }
        }
    }
    println!(
        "knapsack FPTAS: worst value/OPT {:.3} (eps .5), {:.3} (eps .25), {:.3} (eps .1); bounds .5/.75/.9",
        worst[0], worst[1], worst[2]
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 7. Load balancing: LPT.
// ---------------------------------------------------------------------------------------------------------------------
fn lpt(jobs: &[u64], m: usize) -> u64 {
    let mut sorted = jobs.to_vec();
    sorted.sort_by(|a, b| b.cmp(a));
    let mut load = vec![0u64; m];
    for j in sorted {
        let i = (0..m).min_by_key(|&i| load[i]).unwrap();
        load[i] += j;
    }
    *load.iter().max().unwrap()
}

fn makespan_opt(jobs: &[u64], m: usize) -> u64 {
    fn go(i: usize, jobs: &[u64], load: &mut Vec<u64>, best: &mut u64) {
        let cur = *load.iter().max().unwrap();
        if cur >= *best {
            return;
        }
        if i == jobs.len() {
            *best = cur;
            return;
        }
        for k in 0..load.len() {
            load[k] += jobs[i];
            go(i + 1, jobs, load, best);
            load[k] -= jobs[i];
        }
    }
    let mut best = u64::MAX;
    go(0, jobs, &mut vec![0; m], &mut best);
    best
}

fn lpt_demo() {
    let mut rng = Rng::new(7);
    let mut worst = 0f64;
    for _ in 0..1500 {
        let m = 2 + rng.below(3);
        let n = 1 + rng.below(8);
        let jobs: Vec<u64> = (0..n).map(|_| 1 + rng.below(30) as u64).collect();
        let (l, o) = (lpt(&jobs, m), makespan_opt(&jobs, m));
        // (4/3 - 1/(3m)) * OPT = (4m-1)/(3m) * OPT, kept in integers
        assert!(
            3 * m as u64 * l <= (4 * m as u64 - 1) * o,
            "LPT {l} vs OPT {o}, m={m}, jobs={jobs:?}"
        );
        worst = worst.max(l as f64 / o as f64);
    }
    // Graham's tight instance for m=2: jobs 3,3,2,2,2 -> LPT 7, OPT 6 = exactly 7/6 = 4/3 - 1/6.
    assert_eq!(
        (lpt(&[3, 3, 2, 2, 2], 2), makespan_opt(&[3, 3, 2, 2, 2], 2)),
        (7, 6)
    );
    println!(
        "LPT: worst ratio {worst:.3}; tight m=2 instance {{3,3,2,2,2}} gives 7/6 = 4/3 - 1/(3m)"
    );
}

fn main() {
    max_cut_demo();
    k_center_demo();
    knapsack_demo();
    lpt_demo();
    println!("all max-cut, k-center, knapsack and LPT ratios verified");
}
