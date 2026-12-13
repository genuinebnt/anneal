//! RECIPE 6052 (algorithms): randomised algorithms with measured probabilities: Karger's min cut and randomised quicksort and quickselect.
//! LEVEL: advanced
//! Use in: global min-cut and network reliability, sorting and selection that no input can make slow.   Run: cargo run --release --example approximation_randomized_algorithms_karger_and_quicksort
//! COMMON USES: quickselect in std's select_nth_unstable, randomised pivots in sort libraries, network reliability via Karger min-cut, graph partitioning.
#![allow(dead_code)]
//!
//! PART 2, randomised algorithms (Las Vegas: always right, random time; Monte Carlo: random answer, bounded error).
//! Sections 8 and 9 of the approximation set:
//!   - Karger contraction: a fixed min cut survives with probability >= 2/(n(n-1)); repeating C(n,2) ln n times drives the failure
//!     below 1/n. We MEASURE the single-run success rate and the amplified failure rate.
//!   - randomised quicksort: expected comparisons exactly 2(n+1)H_n - 4n; the deterministic first-pivot rule degrades to n^2/2 on
//!     sorted input, the random rule does not (no input is bad, only unlucky coin flips). Quickselect: expected ~3.4n for the median.
//!
//! Referenced only (not implemented here): skip lists and treaps (random priorities give expected O(log n) height), and MinHash
//! (the collision probability of min-of-hash equals Jaccard similarity), see the hashing/probabilistic recipes for sketches.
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
//! Read: https://en.wikipedia.org/wiki/Karger%27s_algorithm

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
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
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
// 8. Karger's contraction algorithm.
// ---------------------------------------------------------------------------------------------------------------------
fn find(p: &mut Vec<usize>, x: usize) -> usize {
    if p[x] != x {
        let r = find(p, p[x]);
        p[x] = r;
    }
    p[x]
}

/// One contraction run: processing edges in a uniformly random order and skipping self-loops is the same as repeatedly
/// contracting a uniformly random remaining edge.
fn karger_once(n: usize, edges: &[Edge], rng: &mut Rng) -> usize {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    rng.shuffle(&mut order);
    let mut parent: Vec<usize> = (0..n).collect();
    let mut comps = n;
    for &i in &order {
        if comps == 2 {
            break;
        }
        let (a, b) = (find(&mut parent, edges[i].0), find(&mut parent, edges[i].1));
        if a != b {
            parent[a] = b;
            comps -= 1;
        }
    }
    edges
        .iter()
        .filter(|&&(a, b)| find(&mut parent, a) != find(&mut parent, b))
        .count()
}

fn min_cut_opt(n: usize, edges: &[Edge]) -> usize {
    (1u32..1 << (n - 1))
        .map(|m| {
            edges
                .iter()
                .filter(|&&(a, b)| (m >> a ^ m >> b) & 1 == 1)
                .count()
        })
        .min()
        .unwrap()
}

fn is_connected(n: usize, edges: &[Edge]) -> bool {
    let mut parent: Vec<usize> = (0..n).collect();
    for &(a, b) in edges {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        parent[ra] = rb;
    }
    (0..n).all(|v| find(&mut parent, v) == find(&mut parent, 0))
}

fn karger_demo() {
    let mut rng = Rng::new(8);
    let n = 8;
    let bound = 2.0 / (n * (n - 1)) as f64;
    let mut graphs = 0;
    while graphs < 6 {
        let edges = random_graph(&mut rng, n, 0.35 + 0.1 * graphs as f64);
        if !is_connected(n, &edges) {
            continue;
        }
        graphs += 1;
        let opt = min_cut_opt(n, &edges);
        let trials = 20_000;
        let hits = (0..trials)
            .filter(|_| karger_once(n, &edges, &mut rng) == opt)
            .count();
        let phat = hits as f64 / trials as f64;
        let sigma = (phat * (1.0 - phat) / trials as f64).sqrt();
        // single run never returns less than the min cut, and finds it with probability >= 2/(n(n-1))
        assert!(
            phat + 5.0 * sigma >= bound,
            "graph {graphs}: success {phat} below bound {bound}"
        );
        println!(
            "  karger graph {graphs}: m={} min cut={opt}  single-run success {phat:.3} (guarantee >= {bound:.4})",
            edges.len()
        );
    }
    // Amplification: C(n,2) ln n independent runs, keep the best; failure probability <= 1/n.
    let runs = ((n * (n - 1) / 2) as f64 * (n as f64).ln()).ceil() as usize;
    let edges = loop {
        let e = random_graph(&mut rng, n, 0.4);
        if is_connected(n, &e) {
            break e;
        }
    };
    let opt = min_cut_opt(n, &edges);
    let reps = 2000;
    let fails = (0..reps)
        .filter(|_| {
            (0..runs)
                .map(|_| karger_once(n, &edges, &mut rng))
                .min()
                .unwrap()
                != opt
        })
        .count();
    let rate = fails as f64 / reps as f64;
    assert!(
        rate <= 1.0 / n as f64 + 0.04,
        "amplified failure rate {rate} exceeds 1/n"
    );
    println!(
        "karger amplification: {runs} runs per attempt, failure rate {rate:.4} over {reps} attempts (bound 1/n = {:.3})",
        1.0 / n as f64
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 9. Randomised quicksort and quickselect: expected comparison counts.
// ---------------------------------------------------------------------------------------------------------------------
fn quicksort(a: &mut [i64], rng: &mut Rng, random_pivot: bool, cmps: &mut u64) {
    if a.len() <= 1 {
        return;
    }
    let p = if random_pivot { rng.below(a.len()) } else { 0 };
    a.swap(0, p);
    let mut i = 1;
    for j in 1..a.len() {
        if a[j] < a[0] {
            a.swap(i, j);
            i += 1;
        }
    }
    *cmps += a.len() as u64 - 1;
    a.swap(0, i - 1);
    let (lo, hi) = a.split_at_mut(i - 1);
    quicksort(lo, rng, random_pivot, cmps);
    quicksort(&mut hi[1..], rng, random_pivot, cmps);
}

fn quickselect(a: &mut [i64], k: usize, rng: &mut Rng, cmps: &mut u64) -> i64 {
    let (mut lo, mut hi) = (0usize, a.len());
    loop {
        if hi - lo == 1 {
            return a[lo];
        }
        let p = lo + rng.below(hi - lo);
        a.swap(lo, p);
        let mut i = lo + 1;
        for j in lo + 1..hi {
            if a[j] < a[lo] {
                a.swap(i, j);
                i += 1;
            }
        }
        *cmps += (hi - lo) as u64 - 1;
        a.swap(lo, i - 1);
        let pivot_pos = i - 1;
        if k == pivot_pos {
            return a[pivot_pos];
        } else if k < pivot_pos {
            hi = pivot_pos;
        } else {
            lo = pivot_pos + 1;
        }
    }
}

fn sorting_demo() {
    let mut rng = Rng::new(9);
    // correctness on 2000 random arrays (with duplicates handled by strict < partition: still terminates and sorts)
    for _ in 0..2000 {
        let n = rng.below(40);
        let a: Vec<i64> = (0..n).map(|_| rng.below(25) as i64).collect();
        let mut sorted = a.clone();
        sorted.sort();
        let mut b = a.clone();
        quicksort(&mut b, &mut rng, true, &mut 0);
        assert_eq!(b, sorted);
        if n > 0 {
            let k = rng.below(n);
            let mut c = a.clone();
            assert_eq!(quickselect(&mut c, k, &mut rng, &mut 0), sorted[k]);
        }
    }
    // expected comparisons for distinct keys
    let n = 1000usize;
    let expected = 2.0 * (n as f64 + 1.0) * harmonic(n) - 4.0 * n as f64;
    let trials = 400;
    let mut total = 0u64;
    for t in 0..trials {
        let mut a: Vec<i64> = (0..n as i64).collect();
        rng.shuffle(&mut a);
        let mut c = 0;
        quicksort(&mut a, &mut rng, true, &mut c);
        total += c;
        let _ = t;
    }
    let mean = total as f64 / trials as f64;
    assert!(
        (mean / expected - 1.0).abs() < 0.02,
        "mean {mean} vs expected {expected}"
    );
    // deterministic first pivot on SORTED input: n(n-1)/2 comparisons exactly
    let mut sorted: Vec<i64> = (0..n as i64).collect();
    let mut c_det = 0;
    quicksort(&mut sorted, &mut rng, false, &mut c_det);
    assert_eq!(c_det, (n * (n - 1) / 2) as u64);
    let mut sorted: Vec<i64> = (0..n as i64).collect();
    let mut c_rand = 0;
    quicksort(&mut sorted, &mut rng, true, &mut c_rand);
    assert!(c_rand < 3 * expected as u64);
    // quickselect: median costs ~ 3.39n comparisons on average
    let mut tot = 0u64;
    for _ in 0..trials {
        let mut a: Vec<i64> = (0..n as i64).collect();
        rng.shuffle(&mut a);
        let mut c = 0;
        assert_eq!(quickselect(&mut a, n / 2, &mut rng, &mut c), (n / 2) as i64);
        tot += c;
    }
    let qs = tot as f64 / trials as f64 / n as f64;
    assert!(qs < 3.8, "quickselect median should cost ~3.4n, got {qs}n");
    println!(
        "quicksort n={n}: mean comparisons {mean:.0} vs exact expectation {expected:.0}; first-pivot on sorted input {c_det} vs random pivot {c_rand}; quickselect median {qs:.2}n"
    );
}

fn main() {
    println!("== randomised ==");
    karger_demo();
    sorting_demo();
    println!("all Karger and quicksort probabilities verified");
}
