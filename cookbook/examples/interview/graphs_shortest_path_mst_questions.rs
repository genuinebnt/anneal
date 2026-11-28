//! RECIPE 4720 (interview): weighted graphs: Network Delay Time (Dijkstra), Cheapest Flights (Bellman-Ford rounds), minimax paths, Prim's MST.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; picking Dijkstra, Bellman-Ford or an MST from what the weights and limits allow.   Run: cargo run --release --example graphs_shortest_path_mst_questions
//! COMMON USES: on-sites, routing, network latency, cheapest itineraries, cabling and clustering.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q18. Network Delay Time (Dijkstra). [Medium] [asked: very common]
//! Q19. Cheapest Flights Within K Stops (Bellman-Ford rounds). [Medium] [asked: very common]
//! Q20. Path With Minimum Effort and Swim in Rising Water (minimax Dijkstra). [Medium] [asked: common]
//! Q21. Min Cost to Connect All Points (Prim's MST). [Medium] [asked: common]
//!
//! THE SET: the graphs questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   graphs_basics_questions                  graph basics: Q25 Q3 Q23
//!   graphs_grid_dfs_questions                islands and flood fill: Q1 Q2 Q12
//!   graphs_grid_bfs_questions                grid BFS: Q4 Q5 Q9
//!   graphs_grid_border_questions             searching from the border: Q6 Q7
//!   graphs_implicit_bfs_questions            implicit state graphs: Q8 Q10 Q11
//!   graphs_coloring_bridges_euler_questions  colouring, bridges and Euler paths: Q13 Q22 Q24
//!   graphs_and_union_find_questions          union-find: Q14 Q15 Q16 Q17
//!   graphs_shortest_path_mst_questions       shortest paths and MST: Q18 Q19 Q20 Q21
//!
//! Every question: statement, approach (brute force then optimal, complexity, pattern), Rust wrinkle, solution(s), a brute-force oracle
//! with 2000 seeded xorshift cases plus edge cases, and what the interviewer is really testing.
//!
//! GRAPH CHECKLIST (say it first in the interview): is it directed? weighted (non-negative? negative?) ? connected? how big are V
//! and E? "shortest" with unit edges -> BFS; non-negative weights -> Dijkstra; at most k edges -> Bellman-Ford rounds; "are these
//! connected" with merges -> union-find; implicit states (locks, words, boards) -> BFS over generated neighbours.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}
const CASES: usize = 2000;

// ---------- shared helpers (the same in every graphs file that uses them) ----------
const DIRS: [(isize, isize); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
fn dims<T>(g: &[Vec<T>]) -> (usize, usize) {
    (g.len(), g.first().map_or(0, |r| r.len()))
}
/// In-bounds neighbours of (r, c) without ever forming a negative `usize`: `checked_add_signed` returns `None` on underflow.
fn neighbors(
    r: usize,
    c: usize,
    rows: usize,
    cols: usize,
    dirs: &'static [(isize, isize)],
) -> impl Iterator<Item = (usize, usize)> {
    dirs.iter().filter_map(move |&(dr, dc)| {
        let (nr, nc) = (r.checked_add_signed(dr)?, c.checked_add_signed(dc)?);
        (nr < rows && nc < cols).then_some((nr, nc))
    })
}
fn n4(r: usize, c: usize, rows: usize, cols: usize) -> impl Iterator<Item = (usize, usize)> {
    neighbors(r, c, rows, cols, &DIRS)
}

struct Uf {
    p: Vec<usize>,
    size: Vec<usize>,
    comps: usize,
}
impl Uf {
    fn new(n: usize) -> Self {
        Uf {
            p: (0..n).collect(),
            size: vec![1; n],
            comps: n,
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.p[x] != x {
            self.p[x] = self.p[self.p[x]]; // path halving
            x = self.p[x];
        }
        x
    }
    /// Returns false when a and b were already connected (that edge closes a cycle).
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        if self.size[a] < self.size[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.p[b] = a;
        self.size[a] += self.size[b];
        self.comps -= 1;
        true
    }
}

// ================================================================================================
/// Q18. NETWORK DELAY TIME. Directed weighted graph, nodes 1..n, `times[i] = (u, v, w)`. A signal starts at node k. How long until all nodes
/// receive it? -1 if some never do.   times [[2,1,1],[2,3,1],[3,4,1]], n = 4, k = 2 -> 2
///
/// APPROACH. Single-source shortest paths with NON-NEGATIVE weights -> DIJKSTRA with a binary heap: O((V + E) log V). Answer = max distance, or
/// -1 if any node is unreachable. Bellman-Ford is O(VE) and also handles negative weights (used as the oracle). BFS only works for unit weights.
/// RUST. `BinaryHeap` is a MAX-heap: wrap entries in `Reverse((dist, node))`. Skip stale entries (`if d > dist[u] { continue }`) instead of
/// a decrease-key, which std does not offer. `u64` distances with `u64::MAX` as infinity; never add to it.
/// INTERVIEWER IS TESTING: the Reverse trick, stale-entry skipping, and that Dijkstra fails with negative edges.
fn network_delay(n: usize, times: &[(usize, usize, u64)], k: usize) -> Option<u64> {
    let mut adj = vec![vec![]; n + 1];
    for &(u, v, w) in times {
        adj[u].push((v, w));
    }
    let mut dist = vec![u64::MAX; n + 1];
    dist[k] = 0;
    let mut heap = BinaryHeap::from([Reverse((0u64, k))]);
    while let Some(Reverse((d, u))) = heap.pop() {
        if d > dist[u] {
            continue;
        }
        for &(v, w) in &adj[u] {
            if d + w < dist[v] {
                dist[v] = d + w;
                heap.push(Reverse((dist[v], v)));
            }
        }
    }
    let worst = *dist[1..].iter().max()?;
    (worst != u64::MAX).then_some(worst)
}
fn q18() {
    let mut rng = Rng::new(18);
    for _ in 0..CASES {
        let n = 1 + rng.below(7);
        let times: Vec<(usize, usize, u64)> = (0..rng.below(14))
            .map(|_| (1 + rng.below(n), 1 + rng.below(n), rng.below(9) as u64))
            .collect();
        let k = 1 + rng.below(n);
        let mut d = vec![u64::MAX; n + 1];
        d[k] = 0;
        for _ in 0..n {
            for &(u, v, w) in &times {
                if d[u] != u64::MAX && d[u] + w < d[v] {
                    d[v] = d[u] + w;
                }
            }
        }
        let worst = *d[1..].iter().max().unwrap();
        assert_eq!(
            network_delay(n, &times, k),
            (worst != u64::MAX).then_some(worst),
            "{times:?} k={k}"
        );
    }
    assert_eq!(
        network_delay(4, &[(2, 1, 1), (2, 3, 1), (3, 4, 1)], 2),
        Some(2)
    );
    assert_eq!(network_delay(2, &[(1, 2, 1)], 2), None);
    assert_eq!(network_delay(1, &[], 1), Some(0));
}

// ================================================================================================
/// Q19. CHEAPEST FLIGHTS WITHIN K STOPS. `flights = (from, to, price)`; cheapest price from src to dst with AT MOST k intermediate stops (so at most k + 1 flights).
///   n = 4, flights [[0,1,100],[1,2,100],[2,0,100],[1,3,600],[2,3,200]], src 0, dst 3, k = 1 -> 700
///
/// APPROACH. Plain Dijkstra is wrong because the cheapest path may use too many hops; state would have to include the hop count. BELLMAN-FORD for
/// exactly k + 1 ROUNDS: round i computes the best cost using at most i flights; each round must read from a COPY of the previous
/// round's distances, otherwise one round can chain several flights. O(k * E), O(V). Alternatives: BFS/Dijkstra over (node, stops) states.
/// RUST. `let prev = dist.clone()` per round (the borrow checker will not stop you from reading the array you mutate by index; the copy is a
/// correctness requirement, not a borrow workaround). Use `i64::MAX / 2` as infinity so adding a price never overflows.
/// INTERVIEWER IS TESTING: why Dijkstra alone fails and the copy-per-round detail.
fn cheapest_flights(
    n: usize,
    flights: &[(usize, usize, i64)],
    src: usize,
    dst: usize,
    k: usize,
) -> Option<i64> {
    let inf = i64::MAX / 2;
    let mut dist = vec![inf; n];
    dist[src] = 0;
    for _ in 0..=k {
        let prev = dist.clone();
        for &(u, v, p) in flights {
            if prev[u] < inf && prev[u] + p < dist[v] {
                dist[v] = prev[u] + p;
            }
        }
    }
    (dist[dst] < inf).then_some(dist[dst])
}
fn flights_brute(
    flights: &[(usize, usize, i64)],
    u: usize,
    dst: usize,
    left: usize,
    cost: i64,
    best: &mut Option<i64>,
) {
    if u == dst {
        *best = Some(best.map_or(cost, |b| b.min(cost)));
    }
    if left == 0 {
        return;
    }
    for &(a, b, p) in flights {
        if a == u {
            flights_brute(flights, b, dst, left - 1, cost + p, best);
        }
    }
}
fn q19() {
    let mut rng = Rng::new(19);
    for _ in 0..CASES {
        let n = 2 + rng.below(5);
        let flights: Vec<(usize, usize, i64)> = (0..rng.below(10))
            .map(|_| (rng.below(n), rng.below(n), 1 + rng.below(9) as i64))
            .collect();
        let (src, dst, k) = (rng.below(n), rng.below(n), rng.below(4));
        let mut best = None;
        flights_brute(&flights, src, dst, k + 1, 0, &mut best);
        assert_eq!(
            cheapest_flights(n, &flights, src, dst, k),
            best,
            "{flights:?} {src}->{dst} k={k}"
        );
    }
    let f = [
        (0, 1, 100),
        (1, 2, 100),
        (2, 0, 100),
        (1, 3, 600),
        (2, 3, 200),
    ];
    assert_eq!(cheapest_flights(4, &f, 0, 3, 1), Some(700));
    assert_eq!(cheapest_flights(4, &f, 0, 3, 2), Some(400));
    assert_eq!(cheapest_flights(4, &f, 0, 3, 0), None);
}

// ================================================================================================
/// Q20. PATH WITH MINIMUM EFFORT (effort of a path = max absolute height difference between consecutive cells; minimise it from top-left to
/// bottom-right) and SWIM IN RISING WATER (cell values are the time it floods; minimise the max value on a path).
///   [[1,2,2],[3,8,2],[5,3,5]] -> effort 2;   swim [[0,2],[1,3]] -> 3
///
/// APPROACH. Both are MINIMAX path problems: the cost of a path is its worst edge/cell, not the sum. Dijkstra still works because
/// `max(cost_so_far, step)` is monotone: pop the node with the smallest bottleneck so far, relax with `max`. O(mn log mn). Alternative:
/// BINARY SEARCH the answer + BFS feasibility ("can I reach the end using only steps <= x?"), O(mn log range), or union-find adding
/// edges in increasing order until start and end connect. The oracle here is the linear threshold search.
/// RUST. Heap of `Reverse((cost, r, c))`; neighbours via the shared `n4` helper; `abs_diff` on unsigned heights avoids the signed subtraction.
/// INTERVIEWER IS TESTING: recognising that sum-Dijkstra is the wrong model and swapping `+` for `max`.
fn min_effort(h: &[Vec<u32>]) -> u32 {
    let (rows, cols) = dims(h);
    let mut best = vec![vec![u32::MAX; cols]; rows];
    best[0][0] = 0;
    let mut heap = BinaryHeap::from([Reverse((0u32, 0usize, 0usize))]);
    while let Some(Reverse((e, r, c))) = heap.pop() {
        if e > best[r][c] {
            continue;
        }
        if (r, c) == (rows - 1, cols - 1) {
            return e;
        }
        for (nr, nc) in n4(r, c, rows, cols) {
            let ne = e.max(h[r][c].abs_diff(h[nr][nc]));
            if ne < best[nr][nc] {
                best[nr][nc] = ne;
                heap.push(Reverse((ne, nr, nc)));
            }
        }
    }
    best[rows - 1][cols - 1]
}
fn swim(g: &[Vec<u32>]) -> u32 {
    let n = g.len();
    let mut best = vec![vec![u32::MAX; n]; n];
    best[0][0] = g[0][0];
    let mut heap = BinaryHeap::from([Reverse((g[0][0], 0usize, 0usize))]);
    while let Some(Reverse((t, r, c))) = heap.pop() {
        if t > best[r][c] {
            continue;
        }
        if (r, c) == (n - 1, n - 1) {
            return t;
        }
        for (nr, nc) in n4(r, c, n, n) {
            let nt = t.max(g[nr][nc]);
            if nt < best[nr][nc] {
                best[nr][nc] = nt;
                heap.push(Reverse((nt, nr, nc)));
            }
        }
    }
    best[n - 1][n - 1]
}
fn reachable_with(
    rows: usize,
    cols: usize,
    ok_step: impl Fn((usize, usize), (usize, usize)) -> bool,
    ok_cell: impl Fn(usize, usize) -> bool,
) -> bool {
    if !ok_cell(0, 0) {
        return false;
    }
    let mut seen = vec![vec![false; cols]; rows];
    seen[0][0] = true;
    let mut stack = vec![(0, 0)];
    while let Some((r, c)) = stack.pop() {
        for (nr, nc) in n4(r, c, rows, cols) {
            if !seen[nr][nc] && ok_cell(nr, nc) && ok_step((r, c), (nr, nc)) {
                seen[nr][nc] = true;
                stack.push((nr, nc));
            }
        }
    }
    seen[rows - 1][cols - 1]
}
fn q20() {
    let mut rng = Rng::new(20);
    for _ in 0..CASES {
        let (rows, cols) = (1 + rng.below(5), 1 + rng.below(5));
        let h: Vec<Vec<u32>> = (0..rows)
            .map(|_| (0..cols).map(|_| rng.below(10) as u32).collect())
            .collect();
        let want = (0..=9)
            .find(|&e| {
                reachable_with(
                    rows,
                    cols,
                    |a, b| h[a.0][a.1].abs_diff(h[b.0][b.1]) <= e,
                    |_, _| true,
                )
            })
            .unwrap();
        assert_eq!(min_effort(&h), want, "{h:?}");
        let n = 1 + rng.below(5);
        let mut vals: Vec<u32> = (0..(n * n) as u32).collect();
        rng.shuffle(&mut vals);
        let g: Vec<Vec<u32>> = vals.chunks(n).map(|c| c.to_vec()).collect();
        let want = (0..(n * n) as u32)
            .find(|&t| reachable_with(n, n, |_, _| true, |r, c| g[r][c] <= t))
            .unwrap();
        assert_eq!(swim(&g), want, "{g:?}");
    }
    assert_eq!(
        min_effort(&[vec![1, 2, 2], vec![3, 8, 2], vec![5, 3, 5]]),
        2
    );
    assert_eq!(swim(&[vec![0, 2], vec![1, 3]]), 3);
}

// ================================================================================================
/// Q21. MIN COST TO CONNECT ALL POINTS. Points in the plane, edge cost = Manhattan distance between any two points. Minimum total cost to connect all
/// points (a minimum spanning tree).   [[0,0],[2,2],[3,10],[5,2],[7,0]] -> 20
///
/// APPROACH. The graph is COMPLETE (E = V^2), so use DENSE PRIM: grow a tree from point 0, keep `best[v]` = cheapest edge from the tree to v, repeatedly add
/// the closest outside vertex and relax: O(V^2) time, O(V) space, no edge list and no heap. KRUSKAL (sort all V^2/2 edges, union-find) costs
/// O(V^2 log V): shown as the oracle. For sparse graphs prefer Kruskal or heap-based Prim: O(E log V).
/// RUST. Distances as `i64` from `abs_diff` casts (`abs_diff` returns unsigned): `(a.0.abs_diff(b.0) + a.1.abs_diff(b.1)) as i64`. Guard the empty input.
/// INTERVIEWER IS TESTING: choosing the dense variant for a complete graph, and the cut property in one sentence.
fn manhattan(a: (i64, i64), b: (i64, i64)) -> i64 {
    (a.0.abs_diff(b.0) + a.1.abs_diff(b.1)) as i64
}
fn mst_prim(p: &[(i64, i64)]) -> i64 {
    let n = p.len();
    if n == 0 {
        return 0;
    }
    let (mut in_tree, mut best, mut total) = (vec![false; n], vec![i64::MAX; n], 0);
    best[0] = 0;
    for _ in 0..n {
        let u = (0..n)
            .filter(|&i| !in_tree[i])
            .min_by_key(|&i| best[i])
            .unwrap();
        in_tree[u] = true;
        total += best[u];
        for v in 0..n {
            if !in_tree[v] {
                best[v] = best[v].min(manhattan(p[u], p[v]));
            }
        }
    }
    total
}
fn mst_kruskal(p: &[(i64, i64)]) -> i64 {
    let mut edges: Vec<(i64, usize, usize)> = vec![];
    for i in 0..p.len() {
        for j in i + 1..p.len() {
            edges.push((manhattan(p[i], p[j]), i, j));
        }
    }
    edges.sort_unstable();
    let mut uf = Uf::new(p.len());
    edges
        .into_iter()
        .filter(|&(_, a, b)| uf.union(a, b))
        .map(|e| e.0)
        .sum()
}
fn q21() {
    let mut rng = Rng::new(21);
    for _ in 0..CASES {
        let pts: Vec<(i64, i64)> = (0..rng.below(9))
            .map(|_| (rng.int(-6, 6), rng.int(-6, 6)))
            .collect();
        assert_eq!(mst_prim(&pts), mst_kruskal(&pts), "{pts:?}");
    }
    assert_eq!(mst_prim(&[(0, 0), (2, 2), (3, 10), (5, 2), (7, 0)]), 20);
    assert_eq!(mst_prim(&[(3, 12), (-2, 5), (-4, 1)]), 18);
    assert_eq!(mst_prim(&[(0, 0)]), 0);
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q18", q18), ("Q19", q19), ("Q20", q20), ("Q21", q21)];
    for (name, q) in qs {
        q();
        println!("{name}: ok");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q18_checks() {
        q18();
    }
    #[test]
    fn q19_checks() {
        q19();
    }
    #[test]
    fn q20_checks() {
        q20();
    }
    #[test]
    fn q21_checks() {
        q21();
    }

    // behaviour the header promises
    #[test]
    fn weighted_paths_on_the_classic_inputs() {
        assert_eq!(
            network_delay(4, &[(2, 1, 1), (2, 3, 1), (3, 4, 1)], 2),
            Some(2)
        );
        assert_eq!(network_delay(2, &[(1, 2, 1)], 2), None);
        assert_eq!(mst_prim(&[(0, 0), (2, 2), (3, 10), (5, 2), (7, 0)]), 20);
    }
}
