//! RECIPE 4719 (interview): DFS structure: Is Graph Bipartite, Critical Connections (bridges), Reconstruct Itinerary (Hierholzer).
//! LEVEL: advanced
//! Use in: preparing for coding interviews; reading a graph's shape from one DFS: two colours, low-links, an Euler path.   Run: cargo run --release --example graphs_coloring_bridges_euler_questions
//! COMMON USES: on-sites, network reliability, scheduling conflicts, route planning.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q13. Is Graph Bipartite and Possible Bipartition (2-colouring). [Medium] [asked: common]
//! Q22. Critical Connections in a Network (bridges via low-link, iterative). [Hard] [asked: common]
//! Q24. Reconstruct Itinerary (Eulerian path, Hierholzer). [Hard] [asked: common]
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

use std::collections::VecDeque;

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

// Copied from Q14 (graphs_and_union_find_questions.rs) so this file runs on its own.
fn count_components(n: usize, edges: &[(usize, usize)]) -> usize {
    let mut uf = Uf::new(n);
    for &(a, b) in edges {
        uf.union(a, b);
    }
    uf.comps
}

// ================================================================================================
/// Q13. IS GRAPH BIPARTITE (adjacency list, may be disconnected) and POSSIBLE BIPARTITION (n people, pairs that dislike each other; split into
/// two groups with no dislike inside a group).
///   [[1,2,3],[0,2],[0,1,3],[0,2]] -> false (odd cycle);   n=4, dislikes [[1,2],[1,3],[2,4]] -> true
///
/// APPROACH. A graph is bipartite iff it has NO ODD CYCLE iff it is 2-colourable. BFS/DFS colour each component: start with colour 0,
/// colour neighbours with the opposite colour; meeting a neighbour with the SAME colour proves an odd cycle. Loop over ALL start nodes
/// (graphs can be disconnected: the classic bug). O(V + E). Union-find with an "enemy" link also works. Brute force: try all 2^V colourings.
/// RUST. `Vec<Option<bool>>` or `Vec<i8>` for colours; a `for start in 0..n` driver around the BFS. Possible Bipartition is 1-indexed:
/// allocate `n + 1` slots. Self-loops make a graph non-bipartite (the colour check catches it).
/// INTERVIEWER IS TESTING: disconnected components, self loops, 1-based ids.
fn is_bipartite(adj: &[Vec<usize>]) -> bool {
    let mut colour: Vec<Option<bool>> = vec![None; adj.len()];
    for s in 0..adj.len() {
        if colour[s].is_some() {
            continue;
        }
        colour[s] = Some(false);
        let mut q = VecDeque::from([s]);
        while let Some(u) = q.pop_front() {
            for &v in &adj[u] {
                match colour[v] {
                    None => {
                        colour[v] = Some(!colour[u].unwrap());
                        q.push_back(v);
                    }
                    Some(c) if c == colour[u].unwrap() => return false,
                    Some(_) => {}
                }
            }
        }
    }
    true
}
fn possible_bipartition(n: usize, dislikes: &[(usize, usize)]) -> bool {
    let mut adj = vec![vec![]; n + 1];
    for &(a, b) in dislikes {
        adj[a].push(b);
        adj[b].push(a);
    }
    is_bipartite(&adj)
}
fn q13() {
    let mut rng = Rng::new(13);
    for _ in 0..CASES {
        let n = 1 + rng.below(8);
        let edges: Vec<(usize, usize)> = (0..rng.below(10))
            .map(|_| (rng.below(n), rng.below(n)))
            .collect();
        let mut adj = vec![vec![]; n];
        for &(a, b) in &edges {
            adj[a].push(b);
            adj[b].push(a);
        }
        let want = (0u32..1 << n).any(|m| edges.iter().all(|&(a, b)| (m >> a & 1) != (m >> b & 1)));
        assert_eq!(is_bipartite(&adj), want, "{edges:?}");
        let dislikes: Vec<(usize, usize)> = edges.iter().map(|&(a, b)| (a + 1, b + 1)).collect();
        assert_eq!(possible_bipartition(n, &dislikes), want);
    }
    assert!(!is_bipartite(&[
        vec![1, 2, 3],
        vec![0, 2],
        vec![0, 1, 3],
        vec![0, 2]
    ]));
    assert!(possible_bipartition(4, &[(1, 2), (1, 3), (2, 4)]));
    assert!(!possible_bipartition(3, &[(1, 2), (1, 3), (2, 3)]));
}

// ================================================================================================
/// Q22. CRITICAL CONNECTIONS IN A NETWORK (find all BRIDGES: edges whose removal disconnects the graph).
///   n = 4, [[0,1],[1,2],[2,0],[1,3]] -> [[1,3]]
///
/// APPROACH. Brute force: remove each edge and recount components, O(E (V + E)). Optimal: Tarjan's LOW-LINK DFS. `tin[v]` = discovery time, `low[v]` = earliest discovery time
/// reachable from v's subtree using at most ONE back edge. A tree edge (u, v) is a bridge iff `low[v] > tin[u]` (v's subtree cannot climb above u). Skip the
/// edge you came from by EDGE ID (not by parent vertex) so parallel edges are handled. O(V + E). Needs an ITERATIVE DFS for big inputs:
/// the stack holds `(node, parent_edge, next_neighbour_index)`.
/// RUST. Re-borrowing: read the stack top into locals, bump its index with `stack[top].2 += 1`, then push or pop: no reference lives across the mutation.
/// Normalise each bridge as `(min, max)` and sort for stable output.
/// INTERVIEWER IS TESTING: the `low[v] > tin[u]` condition (not `>=`, which finds articulation points) and the parent-edge skip.
fn bridges(n: usize, edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut adj = vec![vec![]; n];
    for (id, &(u, v)) in edges.iter().enumerate() {
        adj[u].push((v, id));
        adj[v].push((u, id));
    }
    let (mut tin, mut low, mut timer, mut out) = (vec![usize::MAX; n], vec![0usize; n], 0, vec![]);
    for s in 0..n {
        if tin[s] != usize::MAX {
            continue;
        }
        tin[s] = timer;
        low[s] = timer;
        timer += 1;
        let mut stack = vec![(s, usize::MAX, 0usize)];
        while !stack.is_empty() {
            let top = stack.len() - 1;
            let (u, parent_edge, i) = stack[top];
            if i < adj[u].len() {
                stack[top].2 += 1;
                let (v, id) = adj[u][i];
                if id == parent_edge {
                    continue;
                }
                if tin[v] == usize::MAX {
                    tin[v] = timer;
                    low[v] = timer;
                    timer += 1;
                    stack.push((v, id, 0));
                } else {
                    low[u] = low[u].min(tin[v]); // back edge
                }
            } else {
                stack.pop();
                if let Some(&(p, _, _)) = stack.last() {
                    low[p] = low[p].min(low[u]);
                    if low[u] > tin[p] {
                        out.push((p.min(u), p.max(u)));
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out
}
fn q22() {
    let mut rng = Rng::new(22);
    for _ in 0..CASES {
        let n = 1 + rng.below(8);
        let mut edges: Vec<(usize, usize)> = vec![];
        for _ in 0..rng.below(11) {
            let (a, b) = (rng.below(n), rng.below(n));
            if a != b
                && !edges
                    .iter()
                    .any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a))
            {
                edges.push((a, b));
            }
        }
        let base = count_components(n, &edges);
        let mut want: Vec<(usize, usize)> = (0..edges.len())
            .filter(|&skip| {
                let rest: Vec<_> = edges
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| i != skip)
                    .map(|(_, &e)| e)
                    .collect();
                count_components(n, &rest) > base
            })
            .map(|i| (edges[i].0.min(edges[i].1), edges[i].0.max(edges[i].1)))
            .collect();
        want.sort_unstable();
        assert_eq!(bridges(n, &edges), want, "{edges:?}");
    }
    assert_eq!(bridges(4, &[(0, 1), (1, 2), (2, 0), (1, 3)]), vec![(1, 3)]);
    assert_eq!(bridges(2, &[(0, 1), (0, 1)]), vec![]); // parallel edges: neither is a bridge
}

// ================================================================================================
/// Q24. RECONSTRUCT ITINERARY. Given airline tickets [from, to], rebuild the itinerary starting at "JFK" that uses EVERY ticket exactly once; if several
/// exist return the lexicographically smallest. (A valid itinerary is guaranteed.)
///   [["MUC","LHR"],["JFK","MUC"],["SFO","SJC"],["LHR","SFO"]] -> JFK MUC LHR SFO SJC
///
/// APPROACH. Using every edge exactly once = an EULERIAN PATH. Brute force: backtracking over tickets in lexical order (exponential, the oracle). HIERHOLZER: DFS that
/// always takes the smallest unused outgoing edge, and appends a node to the route only when it is STUCK (no unused edges left); the route is built in reverse, so
/// reverse at the end. The "append on exit" step splices dead-end detours correctly. O(E log E) with sorted adjacency, O(E) after.
/// RUST. Airports are interned to small ids here (id order = lexical order) so each adjacency list is a `Vec<usize>` sorted DESCENDING: `pop()` then yields
/// the smallest remaining destination in O(1). Iterative with an explicit stack, as always. For string airports sort the `Vec<&str>` the same way.
/// INTERVIEWER IS TESTING: knowing it is an Euler path, the post-order append + reverse, and why the dead-end branch must be emitted last.
fn find_itinerary(n: usize, tickets: &[(usize, usize)]) -> Vec<usize> {
    let mut adj = vec![vec![]; n];
    for &(a, b) in tickets {
        adj[a].push(b);
    }
    adj.iter_mut()
        .for_each(|l| l.sort_unstable_by(|x, y| y.cmp(x)));
    let (mut stack, mut route) = (vec![0usize], vec![]);
    while let Some(&u) = stack.last() {
        if let Some(v) = adj[u].pop() {
            stack.push(v);
        } else {
            route.push(u);
            stack.pop();
        }
    }
    route.reverse();
    route
}
fn itinerary_oracle(n: usize, tickets: &[(usize, usize)]) -> Option<Vec<usize>> {
    fn go(u: usize, cnt: &mut Vec<Vec<usize>>, path: &mut Vec<usize>, total: usize) -> bool {
        if path.len() == total + 1 {
            return true;
        }
        for v in 0..cnt.len() {
            if cnt[u][v] > 0 {
                cnt[u][v] -= 1;
                path.push(v);
                if go(v, cnt, path, total) {
                    return true;
                }
                path.pop();
                cnt[u][v] += 1;
            }
        }
        false
    }
    let mut cnt = vec![vec![0usize; n]; n];
    tickets.iter().for_each(|&(a, b)| cnt[a][b] += 1);
    let mut path = vec![0];
    go(0, &mut cnt, &mut path, tickets.len()).then_some(path)
}
fn q24() {
    let mut rng = Rng::new(24);
    for _ in 0..CASES {
        let n = 1 + rng.below(5);
        // a random walk guarantees an Eulerian path from airport 0 exists
        let (mut cur, mut tickets) = (0usize, vec![]);
        for _ in 0..rng.below(9) {
            let next = rng.below(n);
            tickets.push((cur, next));
            cur = next;
        }
        rng.shuffle(&mut tickets);
        let want = itinerary_oracle(n, &tickets).unwrap();
        assert_eq!(find_itinerary(n, &tickets), want, "{tickets:?}");
    }
    // JFK = 0, LHR = 1, MUC = 2, SFO = 3, SJC = 4 (ids chosen in lexical order after JFK)
    assert_eq!(
        find_itinerary(5, &[(2, 1), (0, 2), (3, 4), (1, 3)]),
        vec![0, 2, 1, 3, 4]
    );
    // the dead-end-detour case: JFK->KUL, JFK->NRT, NRT->JFK  =>  JFK NRT JFK KUL
    assert_eq!(
        find_itinerary(3, &[(0, 1), (0, 2), (2, 0)]),
        vec![0, 2, 0, 1]
    );
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q13", q13), ("Q22", q22), ("Q24", q24)];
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
    fn q13_checks() {
        q13();
    }
    #[test]
    fn q22_checks() {
        q22();
    }
    #[test]
    fn q24_checks() {
        q24();
    }

    // behaviour the header promises
    #[test]
    fn colouring_and_bridges_on_small_graphs() {
        assert!(is_bipartite(&[
            vec![1, 3],
            vec![0, 2],
            vec![1, 3],
            vec![0, 2]
        ]));
        assert!(!is_bipartite(&[vec![1, 2], vec![0, 2], vec![0, 1]]));
        let mut b = bridges(4, &[(0, 1), (1, 2), (2, 0), (1, 3)]);
        b.iter_mut().for_each(|e| *e = (e.0.min(e.1), e.0.max(e.1)));
        assert_eq!(b, vec![(1, 3)]);
    }
}
