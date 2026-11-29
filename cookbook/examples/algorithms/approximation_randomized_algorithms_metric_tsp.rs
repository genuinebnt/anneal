//! RECIPE 6050 (algorithms): metric TSP approximations: MST doubling (factor 2) and Christofides-lite (factor 1.5), checked against the optimum.
//! LEVEL: advanced
//! Use in: vehicle routing, delivery and pick-up tours, drilling and plotting order, any "visit every point once" job where the distances obey the triangle inequality.   Run: cargo run --release --example approximation_randomized_algorithms_metric_tsp
//! COMMON USES: tour construction in routing and logistics tools, PCB drilling and pen-plotter ordering, the start tour that a local search (2-opt) then improves.
#![allow(dead_code)]
//!
//! WHAT: section 3 of the approximation set. MST doubling: walk the minimum spanning tree in preorder and skip repeated
//! vertices (shortcut); the tour is <= 2*OPT because MST <= OPT and the triangle inequality makes every shortcut no longer.
//! Christofides-lite: MST plus a minimum matching on the odd-degree vertices (brute-forced, since the instances are tiny),
//! then an Euler tour of that multigraph, then shortcut; the tour is <= 1.5*OPT. Both ratios are ASSERTED against the
//! exact optimum (a brute force over tours) on random point sets, never timings.
//! An algorithm is a rho-approximation if on EVERY instance it returns a feasible answer within a factor rho of the
//! optimum. The lead file of the set, approximation_randomized_algorithms.rs, explains why exact optima on tiny instances
//! are the way to assert a ratio.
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
}

type Edge = (usize, usize);

// ---------------------------------------------------------------------------------------------------------------------
// 3. Metric TSP: MST doubling (2) and Christofides-lite (1.5).
// ---------------------------------------------------------------------------------------------------------------------
type Pt = (f64, f64);
fn dist(a: Pt, b: Pt) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}
fn tour_len(p: &[Pt], t: &[usize]) -> f64 {
    (0..t.len())
        .map(|i| dist(p[t[i]], p[t[(i + 1) % t.len()]]))
        .sum()
}

/// Prim's MST in O(n^2): returns the n-1 edges.
fn mst(p: &[Pt]) -> Vec<Edge> {
    let n = p.len();
    let (mut in_tree, mut best, mut from) = (vec![false; n], vec![f64::INFINITY; n], vec![0; n]);
    best[0] = 0.0;
    let mut edges = vec![];
    for _ in 0..n {
        let u = (0..n)
            .filter(|&v| !in_tree[v])
            .min_by(|&a, &b| best[a].total_cmp(&best[b]))
            .unwrap();
        in_tree[u] = true;
        if u != 0 {
            edges.push((from[u], u));
        }
        for v in 0..n {
            if !in_tree[v] && dist(p[u], p[v]) < best[v] {
                best[v] = dist(p[u], p[v]);
                from[v] = u;
            }
        }
    }
    edges
}

/// Shortcutting an Euler circuit = keep the first visit of each vertex. The triangle inequality makes this never longer.
fn shortcut(circuit: &[usize], n: usize) -> Vec<usize> {
    let mut seen = vec![false; n];
    circuit
        .iter()
        .copied()
        .filter(|&v| !std::mem::replace(&mut seen[v], true))
        .collect()
}

/// Euler circuit by Hierholzer on a multigraph given as an edge list (all degrees must be even, graph connected).
fn euler_circuit(n: usize, edges: &[Edge]) -> Vec<usize> {
    let mut adj: Vec<Vec<(usize, usize)>> = vec![vec![]; n];
    for (id, &(a, b)) in edges.iter().enumerate() {
        adj[a].push((b, id));
        adj[b].push((a, id));
    }
    assert!(
        adj.iter().all(|a| a.len() % 2 == 0),
        "Euler circuit needs even degrees"
    );
    let (mut used, mut ptr) = (vec![false; edges.len()], vec![0; n]);
    let (mut stack, mut circuit) = (vec![0], vec![]);
    while let Some(&v) = stack.last() {
        while ptr[v] < adj[v].len() && used[adj[v][ptr[v]].1] {
            ptr[v] += 1;
        }
        if ptr[v] < adj[v].len() {
            let (to, id) = adj[v][ptr[v]];
            used[id] = true;
            stack.push(to);
        } else {
            circuit.push(v);
            stack.pop();
        }
    }
    assert_eq!(circuit.len(), edges.len() + 1, "graph must be connected");
    circuit
}

fn tsp_mst_doubling(p: &[Pt]) -> Vec<usize> {
    // Doubling every MST edge makes all degrees even; the Euler circuit then equals a DFS walk. Shortcut it.
    let edges = mst(p);
    let doubled: Vec<Edge> = edges.iter().flat_map(|&e| [e, e]).collect();
    shortcut(&euler_circuit(p.len(), &doubled), p.len())
}

/// Minimum-weight perfect matching on `odd` by plain recursion (<= 7*5*3*1 = 105 leaves for 8 vertices).
fn min_matching(p: &[Pt], odd: &[usize]) -> (f64, Vec<Edge>) {
    if odd.is_empty() {
        return (0.0, vec![]);
    }
    let a = odd[0];
    let mut best = (f64::INFINITY, vec![]);
    for j in 1..odd.len() {
        let rest: Vec<usize> = odd
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != 0 && i != j)
            .map(|(_, &v)| v)
            .collect();
        let (c, mut m) = min_matching(p, &rest);
        let c = c + dist(p[a], p[odd[j]]);
        if c < best.0 {
            m.push((a, odd[j]));
            best = (c, m);
        }
    }
    best
}

fn tsp_christofides_lite(p: &[Pt]) -> Vec<usize> {
    let mut edges = mst(p);
    let mut deg = vec![0; p.len()];
    edges.iter().for_each(|&(a, b)| {
        deg[a] += 1;
        deg[b] += 1;
    });
    let odd: Vec<usize> = (0..p.len()).filter(|&v| deg[v] % 2 == 1).collect();
    assert!(odd.len().is_multiple_of(2), "handshake lemma");
    edges.extend(min_matching(p, &odd).1);
    shortcut(&euler_circuit(p.len(), &edges), p.len())
}

fn tsp_opt(p: &[Pt]) -> f64 {
    fn go(p: &[Pt], path: &mut Vec<usize>, used: &mut Vec<bool>, len: f64, best: &mut f64) {
        if len >= *best {
            return;
        }
        if path.len() == p.len() {
            *best = best.min(len + dist(p[*path.last().unwrap()], p[0]));
            return;
        }
        for v in 1..p.len() {
            if !used[v] {
                used[v] = true;
                path.push(v);
                go(
                    p,
                    path,
                    used,
                    len + dist(p[path[path.len() - 2]], p[v]),
                    best,
                );
                path.pop();
                used[v] = false;
            }
        }
    }
    let mut best = f64::INFINITY;
    go(p, &mut vec![0], &mut vec![false; p.len()], 0.0, &mut best);
    best
}

fn is_perm(t: &[usize], n: usize) -> bool {
    let mut s = t.to_vec();
    s.sort();
    s == (0..n).collect::<Vec<_>>()
}

fn tsp_demo() {
    let mut rng = Rng::new(3);
    let (mut w2, mut w15) = (0f64, 0f64);
    for _ in 0..1500 {
        let n = 3 + rng.below(6);
        let p: Vec<Pt> = (0..n)
            .map(|_| (rng.below(100) as f64, rng.below(100) as f64))
            .collect();
        let opt = tsp_opt(&p);
        let (t2, t15) = (tsp_mst_doubling(&p), tsp_christofides_lite(&p));
        assert!(is_perm(&t2, n) && is_perm(&t15, n));
        let (l2, l15) = (tour_len(&p, &t2), tour_len(&p, &t15));
        assert!(l2 <= 2.0 * opt + 1e-9, "doubling {l2} > 2*{opt}");
        assert!(
            l15 <= 1.5 * opt + 1e-9,
            "christofides-lite {l15} > 1.5*{opt}"
        );
        assert!(l2 + 1e-9 >= opt && l15 + 1e-9 >= opt);
        if opt > 0.0 {
            w2 = w2.max(l2 / opt);
            w15 = w15.max(l15 / opt);
        }
    }
    println!(
        "metric TSP: MST-doubling worst {w2:.3} (bound 2), Christofides-lite worst {w15:.3} (bound 1.5)"
    );
}

fn main() {
    tsp_demo();
    println!("all metric TSP ratios verified");
}
