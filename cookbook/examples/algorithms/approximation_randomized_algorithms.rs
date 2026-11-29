//! RECIPE 890 (algorithms): approximation algorithms with proven ratios: vertex cover by maximal matching and greedy set cover.
//! LEVEL: advanced
//! Use in: NP-hard optimisation where "within a guaranteed factor, fast" beats "optimal, maybe never" (covering problems: monitors, tests, guards).   Run: cargo run --release --example approximation_randomized_algorithms
//! COMMON USES: greedy set cover for test-suite minimisation and monitor placement, vertex cover by matching for placing guards or probes on every link of a network.
//! Course: CMU 15-451/651 (approximation and randomised algorithms lectures); Vazirani, "Approximation Algorithms"; Motwani and Raghavan, "Randomized Algorithms".
#![allow(dead_code)]
//!
//! PART 1, approximation: an algorithm is a rho-approximation if on EVERY instance it returns a feasible answer within a
//! factor rho of the optimum. Each routine below is paired with a brute-force optimum on tiny instances, and the
//! ratio is ASSERTED on 1500 random instances (never timings):
//!   - vertex cover, maximal matching: take both ends of each greedily picked disjoint edge; size <= 2*OPT because OPT needs
//!     one endpoint per matched edge.
//!   - set cover, greedy (take the set covering the most uncovered elements): <= H(d)*OPT, d = largest set size, H = harmonic.
//!
//! WHY exact optima on tiny instances: a ratio can only be "asserted" against the true OPT; for n <= 10 brute force is cheap and
//! the proofs' worst cases (factor close to rho) show up often enough on random small inputs to catch an off-by-one in the algorithm.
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
//! Read: https://en.wikipedia.org/wiki/Approximation_algorithm ;
//! Vazirani "Approximation Algorithms" and Motwani/Raghavan "Randomized Algorithms" (books, cited by title only).
//!
//! TRY NEXT:
//!   - [S] In `vertex_cover_matching`, iterate the edges in a different order (reverse, or by degree). Does the worst measured ratio
//!     change? Predict, then print it; then explain why the 2-factor proof does not care.
//!   - [M] Replace `greedy` set cover by "pick sets in index order" and find, by random search, an instance where its ratio exceeds H(d);
//!     then build the classic instance that makes the REAL greedy lose by ~ln n.

use std::collections::HashMap;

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

fn harmonic(d: usize) -> f64 {
    (1..=d).map(|i| 1.0 / i as f64).sum()
}

// ---------------------------------------------------------------------------------------------------------------------
// 1. Vertex cover: maximal matching, 2-approximation.
// ---------------------------------------------------------------------------------------------------------------------
fn vertex_cover_matching(n: usize, edges: &[Edge]) -> Vec<usize> {
    let mut covered = vec![false; n];
    for &(a, b) in edges {
        if !covered[a] && !covered[b] {
            // (a, b) joins the matching; every cover must contain a or b, we take BOTH.
            covered[a] = true;
            covered[b] = true;
        }
    }
    (0..n).filter(|&v| covered[v]).collect()
}

fn is_cover(edges: &[Edge], cover: &[usize]) -> bool {
    edges
        .iter()
        .all(|(a, b)| cover.contains(a) || cover.contains(b))
}

fn vertex_cover_opt(n: usize, edges: &[Edge]) -> usize {
    (0u32..1 << n)
        .filter(|&m| {
            edges
                .iter()
                .all(|&(a, b)| m >> a & 1 == 1 || m >> b & 1 == 1)
        })
        .map(|m| m.count_ones() as usize)
        .min()
        .unwrap()
}

fn vertex_cover_demo() {
    let mut rng = Rng::new(1);
    let mut worst = 0f64;
    for _ in 0..1500 {
        let n = 2 + rng.below(9);
        let dens = 0.2 + 0.4 * rng.below(3) as f64 / 2.0;
        let edges = random_graph(&mut rng, n, dens);
        let cover = vertex_cover_matching(n, &edges);
        let opt = vertex_cover_opt(n, &edges);
        assert!(is_cover(&edges, &cover), "returned set must be a cover");
        assert!(cover.len() <= 2 * opt, "{} > 2*{opt}", cover.len());
        if opt > 0 {
            worst = worst.max(cover.len() as f64 / opt as f64);
        }
    }
    println!("vertex cover (matching): worst ratio {worst:.2} (bound 2)");
}

// ---------------------------------------------------------------------------------------------------------------------
// 2. Set cover: greedy, H(d)-approximation.
// ---------------------------------------------------------------------------------------------------------------------
fn greedy_set_cover(universe: u32, sets: &[u32]) -> Vec<usize> {
    let (mut left, mut chosen) = (universe, vec![]);
    while left != 0 {
        let best = (0..sets.len())
            .max_by_key(|&i| ((sets[i] & left).count_ones(), std::cmp::Reverse(i)))
            .unwrap();
        assert!(sets[best] & left != 0, "instance must be coverable");
        left &= !sets[best];
        chosen.push(best);
    }
    chosen
}

fn set_cover_opt(universe: u32, sets: &[u32]) -> usize {
    (0u32..1 << sets.len())
        .filter(|&m| {
            (0..sets.len())
                .filter(|&i| m >> i & 1 == 1)
                .fold(0, |acc, i| acc | sets[i])
                & universe
                == universe
        })
        .map(|m| m.count_ones() as usize)
        .min()
        .unwrap()
}

fn set_cover_demo() {
    let mut rng = Rng::new(2);
    let mut worst = 0f64;
    for _ in 0..1500 {
        let n = 3 + rng.below(8);
        let universe = (1u32 << n) - 1;
        let k = 3 + rng.below(6);
        let mut sets: Vec<u32> = (0..k)
            .map(|_| (rng.next() as u32 & universe) | 1 << rng.below(n))
            .collect();
        // Guarantee coverage: put every uncovered element into a random set.
        let covered = sets.iter().fold(0, |a, &s| a | s);
        for e in 0..n {
            if covered >> e & 1 == 0 {
                let i = rng.below(k);
                sets[i] |= 1 << e;
            }
        }
        let g = greedy_set_cover(universe, &sets);
        let opt = set_cover_opt(universe, &sets);
        let d = sets.iter().map(|s| s.count_ones() as usize).max().unwrap();
        let bound = harmonic(d) * opt as f64;
        assert!(
            g.len() as f64 <= bound + 1e-9,
            "greedy {} > H({d})*{opt}",
            g.len()
        );
        worst = worst.max(g.len() as f64 / opt as f64);
    }
    println!(
        "set cover (greedy): worst ratio {worst:.2} (bound H(d) <= H(10) = {:.2})",
        harmonic(10)
    );
}

fn main() {
    println!("== approximation ==");
    vertex_cover_demo();
    set_cover_demo();
    let _unused: HashMap<u8, u8> = HashMap::new();
    println!("all vertex cover and set cover ratios verified");
}
