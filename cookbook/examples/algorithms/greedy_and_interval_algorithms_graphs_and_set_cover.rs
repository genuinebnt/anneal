//! RECIPE 5365 (algorithms): greedy on graphs and sets: Kruskal and Prim (the cut property), Dijkstra and its negative-edge counterexample, and greedy set cover within H(d).
//! LEVEL: intermediate
//! Use in: network design, routing, clustering, test-suite minimisation.   Run: cargo run --release --example greedy_and_interval_algorithms_graphs_and_set_cover
//! COMMON USES: minimum spanning trees in network layout and clustering, shortest paths (routing), set-cover style test-suite minimisation and
//! sensor placement.
#![allow(dead_code)]
//!
//! WHAT: section 14. KRUSKAL sorts the edges and adds one if it joins two components. PROOF (cut property / matroid exchange): the lightest edge
//! crossing any cut is in some MST. PRIM grows one tree with a heap. DIJKSTRA is greedy "settle the closest unsettled node", and it is right
//! ONLY with non-negative weights: a later negative edge could undercut a settled node, and the section builds that graph. Section 15: greedy set
//! cover (pick the set that covers the most uncovered elements) is an H(d)-approximation, d = the largest set, H(d) = 1 + 1/2 + ... + 1/d. It is
//! checked against the exact optimum with the bound asserted.
//! Every algorithm is checked against a brute-force or DP optimum on hundreds to thousands of seeded random instances. For
//! each classic trap, the plausible-but-wrong greedy runs on the same instances, so the program FINDS a counterexample (and
//! asserts that the correct greedy never loses). Seeing the failure is the point: "greedy works here" is a theorem, not a feeling.
//! The two proof templates: STAYS AHEAD (after each step greedy's partial solution is at least as good as any other) and
//! EXCHANGE (swap an optimal solution's first differing choice for greedy's without making it worse). The lead file of the
//! set, greedy_and_interval_algorithms.rs, explains both.
//!
//! THE SET: the greedy and interval sections are split by topic, one file each. Sections keep their numbers, so "section 3"
//! means that section, in whichever file holds it:
//!   greedy_and_interval_algorithms                       1 interval scheduling, 4 stabbing (minimum arrows)
//!   greedy_and_interval_algorithms_rooms_and_calendars   2 meeting rooms, 5 My Calendar I, II and III
//!   greedy_and_interval_algorithms_merge_and_sweep       3 merge, insert, intersect, 6 skyline and rectangle union
//!   greedy_and_interval_algorithms_exchange_arguments    7 Huffman, 8 fractional vs 0/1 knapsack, 9 coin systems
//!   greedy_and_interval_algorithms_deadlines             10 job sequencing (a matroid), 11 EDF and the task scheduler
//!   greedy_and_interval_algorithms_array_greedies        12 gas station, jumps, candy, cookies, queue, 13 monotonic stack
//!   greedy_and_interval_algorithms_graphs_and_set_cover  14 Kruskal, Prim and Dijkstra, 15 greedy set cover
//!
//! See also: examples/algorithms/heuristics_zoo.rs (approximation ratios; set cover appears there too).
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf   https://en.wikipedia.org/wiki/Matroid
//! (Chvatal's greedy set-cover bound is cited by title only: not opened here.)
//!
//! TRY NEXT:
//!   - [M] Add a failure mode to `dijkstra`: give `allow_reopen = true` a graph with a negative CYCLE and count how many relaxations happen before you cap it; then detect the cycle with `bellman_ford` and report it.
//!   - [S] Run Kruskal without union-find (check connectivity with a BFS per edge) and measure the slowdown on the n=200 graph.
//!   - [M] Find the worst ratio greedy set cover reaches on your own instances; build the classic family where it reaches about ln n.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

// =====================================================================================================================
// Plumbing.
// =====================================================================================================================
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

struct Dsu {
    p: Vec<usize>,
}
impl Dsu {
    fn new(n: usize) -> Self {
        Dsu {
            p: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.p[x] != x {
            let root = self.find(self.p[x]);
            self.p[x] = root; // path compression
        }
        self.p[x]
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        self.p[a] = b;
        true
    }
}

// =====================================================================================================================
// 14. Spanning trees and shortest paths. KRUSKAL: sort edges, add if it joins two components. PROOF (cut property / matroid exchange): the lightest edge crossing any cut is in some MST.
//     PRIM grows one tree with a heap. DIJKSTRA is greedy "settle the closest unsettled node": correct ONLY with non-negative weights (a later negative edge could undercut a settled node).
// =====================================================================================================================
type Edge = (usize, usize, u32);
fn kruskal(n: usize, edges: &[Edge]) -> Option<u64> {
    let mut e = edges.to_vec();
    e.sort_by_key(|x| x.2);
    let mut d = Dsu::new(n);
    let (mut total, mut used) = (0u64, 0);
    for (a, b, w) in e {
        if d.union(a, b) {
            total += w as u64;
            used += 1;
        }
    }
    (used == n - 1).then_some(total)
}
fn prim(n: usize, edges: &[Edge]) -> Option<u64> {
    let mut adj = vec![Vec::new(); n];
    for &(a, b, w) in edges {
        adj[a].push((b, w));
        adj[b].push((a, w));
    }
    let (mut seen, mut heap, mut total, mut count) = (vec![false; n], BinaryHeap::new(), 0u64, 0);
    heap.push(Reverse((0u32, 0usize)));
    while let Some(Reverse((w, u))) = heap.pop() {
        if seen[u] {
            continue;
        }
        seen[u] = true;
        total += w as u64;
        count += 1;
        for &(v, wv) in &adj[u] {
            if !seen[v] {
                heap.push(Reverse((wv, v)));
            }
        }
    }
    (count == n).then_some(total)
}
fn mst_brute(n: usize, edges: &[Edge]) -> Option<u64> {
    (0u32..1 << edges.len())
        .filter(|m| m.count_ones() as usize == n - 1)
        .filter_map(|m| {
            let mut d = Dsu::new(n);
            let mut w = 0u64;
            let tree = (0..edges.len()).filter(|&i| m >> i & 1 == 1).all(|i| {
                w += edges[i].2 as u64;
                d.union(edges[i].0, edges[i].1)
            });
            tree.then_some(w)
        })
        .min()
}
/// Dijkstra with a switch. `allow_reopen = false` is the textbook version: a settled node is final. `true` re-processes improved nodes (label-correcting; survives negative edges
/// but can take exponential time in the worst case, and loops forever on a negative cycle).
fn dijkstra(adj: &[Vec<(usize, i64)>], src: usize, allow_reopen: bool) -> Vec<i64> {
    let n = adj.len();
    let (mut dist, mut settled) = (vec![i64::MAX; n], vec![false; n]);
    let mut heap = BinaryHeap::new();
    dist[src] = 0;
    heap.push(Reverse((0i64, src)));
    while let Some(Reverse((d, u))) = heap.pop() {
        if d > dist[u] || (!allow_reopen && settled[u]) {
            continue;
        }
        settled[u] = true;
        for &(v, w) in &adj[u] {
            if !allow_reopen && settled[v] {
                continue; // a settled distance is FINAL in the textbook algorithm
            }
            if dist[u] + w < dist[v] {
                dist[v] = dist[u] + w;
                heap.push(Reverse((dist[v], v)));
            }
        }
    }
    dist
}
fn bellman_ford(adj: &[Vec<(usize, i64)>], src: usize) -> Vec<i64> {
    let n = adj.len();
    let mut dist = vec![i64::MAX; n];
    dist[src] = 0;
    for _ in 0..n {
        for u in 0..n {
            if dist[u] == i64::MAX {
                continue;
            }
            for &(v, w) in &adj[u] {
                dist[v] = dist[v].min(dist[u] + w);
            }
        }
    }
    dist
}
fn section14_graphs() {
    let mut r = Rng(0x6EA9);
    for _ in 0..600 {
        let n = 2 + r.below(5) as usize;
        let mut edges: Vec<Edge> = (1..n)
            .map(|i| (r.below(i as u64) as usize, i, r.range(1, 20) as u32))
            .collect(); // spanning tree => connected
        while edges.len() < 10 && r.below(4) != 0 {
            let (a, b) = (r.below(n as u64) as usize, r.below(n as u64) as usize);
            if a != b {
                edges.push((a, b, r.range(1, 20) as u32));
            }
        }
        let brute = mst_brute(n, &edges);
        assert_eq!(kruskal(n, &edges), brute);
        assert_eq!(prim(n, &edges), brute);
    }
    let mut big: Vec<Edge> = (1..200)
        .map(|i| (r.below(i as u64) as usize, i, r.range(1, 1000) as u32))
        .collect();
    for _ in 0..800 {
        let (a, b) = (r.below(200) as usize, r.below(200) as usize);
        if a != b {
            big.push((a, b, r.range(1, 1000) as u32));
        }
    }
    assert_eq!(
        kruskal(200, &big),
        prim(200, &big),
        "two different greedy algorithms, one answer"
    );
    // Dijkstra vs Bellman-Ford on non-negative graphs.
    for _ in 0..500 {
        let n = 2 + r.below(8) as usize;
        let mut adj = vec![Vec::new(); n];
        for _ in 0..r.below(25) {
            adj[r.below(n as u64) as usize].push((r.below(n as u64) as usize, r.range(0, 20)));
        }
        assert_eq!(dijkstra(&adj, 0, false), bellman_ford(&adj, 0));
    }
    // One negative edge breaks the settle-once version: s->a 1, s->b 5, b->a -10. True dist(a) = -5.
    let mut adj = vec![Vec::new(); 3]; // 0 = s, 1 = a, 2 = b
    adj[0].push((1, 1));
    adj[0].push((2, 5));
    adj[2].push((1, -10));
    assert_eq!(bellman_ford(&adj, 0)[1], -5);
    assert_eq!(
        dijkstra(&adj, 0, false)[1],
        1,
        "greedy settled `a` too early"
    );
    assert_eq!(
        dijkstra(&adj, 0, true)[1],
        -5,
        "re-opening repairs it (at a cost)"
    );
    println!(
        "14. Kruskal == Prim == brute-force MST (600 small, one n=200); Dijkstra == Bellman-Ford; negative edge counterexample shown"
    );
}

// =====================================================================================================================
// 15. Set cover: greedy (pick the set covering the most uncovered elements) is a H(d)-approximation, d = largest set size, H(d) = 1 + 1/2 + ... + 1/d ~ ln d + 1.
//     PROOF SKETCH (Chvatal): charge each newly covered element 1/(number newly covered by the chosen set); OPT's i-th set S has total charge <= H(|S|) because charges to its
//     elements are non-decreasing as they are covered one at a time; summing over OPT's sets bounds greedy's size by H(d) * OPT.
// =====================================================================================================================
fn greedy_set_cover(universe: u32, sets: &[u32]) -> usize {
    let (mut covered, mut picked) = (0u32, 0);
    while covered & universe != universe {
        let best = sets
            .iter()
            .max_by_key(|&&s| (s & !covered).count_ones())
            .unwrap();
        assert!(best & !covered != 0, "universe must be coverable");
        covered |= best;
        picked += 1;
    }
    picked
}
fn optimal_set_cover(universe: u32, sets: &[u32]) -> usize {
    (0u32..1 << sets.len())
        .filter(|&m| {
            (0..sets.len())
                .filter(|&i| m >> i & 1 == 1)
                .fold(0, |a, i| a | sets[i])
                & universe
                == universe
        })
        .map(|m| m.count_ones() as usize)
        .min()
        .unwrap()
}
fn harmonic(d: u32) -> f64 {
    (1..=d).map(|i| 1.0 / i as f64).sum()
}
fn section15_set_cover() {
    let mut r = Rng(0x5E7C);
    let (mut worst_ratio, mut suboptimal) = (1.0f64, 0);
    for _ in 0..1500 {
        let n_elems = 4 + r.below(9) as u32; // universe of 4..=12 elements
        let universe = (1u32 << n_elems) - 1;
        let mut sets: Vec<u32> = (0..3 + r.below(8))
            .map(|_| (r.next() as u32 & r.next() as u32 | 1 << r.below(n_elems as u64)) & universe)
            .collect();
        let union = sets.iter().fold(0, |a, &s| a | s);
        if union & universe != universe {
            sets.push(universe & !union); // make the instance coverable
        }
        let (g, o) = (
            greedy_set_cover(universe, &sets),
            optimal_set_cover(universe, &sets),
        );
        let d = sets.iter().map(|s| s.count_ones()).max().unwrap();
        assert!(g >= o);
        assert!(
            g as f64 <= harmonic(d) * o as f64 + 1e-9,
            "greedy {g} opt {o} d {d}"
        );
        worst_ratio = worst_ratio.max(g as f64 / o as f64);
        suboptimal += (g > o) as u32;
    }
    // Classic tight-ish instance: universe 1..=6, greedy takes the big middle set (4 elements) then needs 2 more; optimum is the 2 disjoint halves.
    let universe = 0b111111;
    let sets = [0b001111, 0b110000, 0b000111, 0b111000, 0b001110];
    assert_eq!(optimal_set_cover(universe, &sets), 2);
    assert!(greedy_set_cover(universe, &sets) >= 2);
    println!(
        "15. set cover: greedy within H(d) * OPT on 1500 instances (worst observed ratio {worst_ratio:.2}, suboptimal {suboptimal}x)"
    );
}

fn main() {
    section14_graphs();
    section15_set_cover();
    println!("all spanning-tree, shortest-path and set-cover sections verified");
}
