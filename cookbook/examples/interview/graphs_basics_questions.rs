//! RECIPE 4714 (interview): graph basics: adjacency list, matrix, edge list and CSR, Clone Graph two ways, Town Judge and Star Graph.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; choosing a graph representation, and owning a cyclic graph in Rust.   Run: cargo run --release --example graphs_basics_questions
//! COMMON USES: phone screens and on-sites, routing tables, dependency and social graphs, any adjacency data.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q25. Graph representations: adjacency list vs matrix vs edge list vs CSR, and the grid-as-graph neighbour helper with `checked_add_signed`. [Easy] [asked: very common]
//! Q3. Clone Graph (arena indices and the `Rc<RefCell<..>>` version). [Medium] [asked: very common]
//! Q23. Find the Town Judge and Find Center of Star Graph (degree tricks). [Easy] [asked: common]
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

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;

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

// ================================================================================================
/// Q25. GRAPH REPRESENTATIONS: when to use an ADJACENCY LIST, ADJACENCY MATRIX, EDGE LIST or CSR, and how to treat a GRID as a graph safely.
///   interviewer: "n = 10^5 nodes, m = 3 * 10^5 edges, run many BFS: what do you store?"
///
/// APPROACH. Matrix: O(V^2) space, O(1) edge test, O(V) to enumerate neighbours: good only for dense or tiny graphs (V <= ~5000) and Floyd-Warshall.
/// Adjacency list (`Vec<Vec<usize>>`): O(V + E) space, O(deg) enumeration, O(deg) edge test: the default. Edge list (`Vec<(u, v, w)>`): O(E), perfect for
/// Kruskal, Bellman-Ford and input parsing, bad for neighbour queries. CSR (compressed sparse row: one `offsets` array of V + 1 and one flat
/// `targets` array of E): the list's complexity with ONE allocation and sequential memory, fastest to traverse, immutable once built. Grids need no
/// explicit graph at all: neighbours are computed from coordinates with a direction table.
/// RUST. Build CSR by counting sort: count degrees, prefix-sum into offsets, then place targets. For grids use `r.checked_add_signed(dr)` (returns `None`
/// if it would go below 0) then `< rows`; casting to `i32`/`isize` and back, or `r - 1` on `usize`, is the classic panic/wraparound bug.
/// INTERVIEWER IS TESTING: that you can justify the choice from V, E and the operation mix, and that grid code never underflows.
struct Graphs {
    n: usize,
    edges: Vec<(usize, usize)>,
}
impl Graphs {
    fn adj_list(&self) -> Vec<Vec<usize>> {
        let mut a = vec![vec![]; self.n];
        for &(u, v) in &self.edges {
            a[u].push(v);
            a[v].push(u);
        }
        a
    }
    fn matrix(&self) -> Vec<Vec<bool>> {
        let mut m = vec![vec![false; self.n]; self.n];
        for &(u, v) in &self.edges {
            m[u][v] = true;
            m[v][u] = true;
        }
        m
    }
    fn csr(&self) -> (Vec<usize>, Vec<usize>) {
        let mut offsets = vec![0usize; self.n + 1];
        for &(u, v) in &self.edges {
            offsets[u + 1] += 1;
            offsets[v + 1] += 1;
        }
        for i in 0..self.n {
            offsets[i + 1] += offsets[i];
        }
        let mut next = offsets.clone();
        let mut targets = vec![0usize; offsets[self.n]];
        for &(u, v) in &self.edges {
            targets[next[u]] = v;
            next[u] += 1;
            targets[next[v]] = u;
            next[v] += 1;
        }
        (offsets, targets)
    }
}
fn q25() {
    let mut rng = Rng::new(25);
    for _ in 0..CASES {
        let n = 1 + rng.below(8);
        let mut edges: Vec<(usize, usize)> = vec![];
        for _ in 0..rng.below(12) {
            let (a, b) = (rng.below(n), rng.below(n));
            if a != b
                && !edges
                    .iter()
                    .any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a))
            {
                edges.push((a, b));
            }
        }
        let g = Graphs { n, edges };
        let (list, matrix, (offsets, targets)) = (g.adj_list(), g.matrix(), g.csr());
        for u in 0..n {
            let from_list: BTreeSet<usize> = list[u].iter().copied().collect();
            let from_matrix: BTreeSet<usize> = (0..n).filter(|&v| matrix[u][v]).collect();
            let from_csr: BTreeSet<usize> = targets[offsets[u]..offsets[u + 1]]
                .iter()
                .copied()
                .collect();
            assert_eq!(from_list, from_matrix);
            assert_eq!(from_list, from_csr);
            assert_eq!(
                list[u].len(),
                offsets[u + 1] - offsets[u],
                "degree must agree"
            );
        }
        assert_eq!(targets.len(), 2 * g.edges.len());
        // grid neighbour helper against signed arithmetic
        let (rows, cols) = (1 + rng.below(5), 1 + rng.below(5));
        let (r, c) = (rng.below(rows), rng.below(cols));
        let got: BTreeSet<(usize, usize)> = n4(r, c, rows, cols).collect();
        let want: BTreeSet<(usize, usize)> = DIRS
            .iter()
            .map(|&(dr, dc)| (r as i64 + dr as i64, c as i64 + dc as i64))
            .filter(|&(a, b)| a >= 0 && b >= 0 && a < rows as i64 && b < cols as i64)
            .map(|(a, b)| (a as usize, b as usize))
            .collect();
        assert_eq!(got, want);
    }
    assert_eq!(n4(0, 0, 1, 1).count(), 0);
    assert_eq!(n4(0, 0, 2, 2).count(), 2);
    assert_eq!(n4(1, 1, 3, 3).count(), 4);
    assert_eq!(0usize.checked_add_signed(-1), None); // the underflow that `r - 1` would turn into a panic
}

// ================================================================================================
/// Q3. CLONE GRAPH. Deep-copy a connected undirected graph given a reference to one node (each node: a value and a list of neighbours).
///   adjacency [[2,4],[1,3],[2,4],[1,3]] -> an independent copy with the same shape
///
/// APPROACH. Traverse (BFS/DFS) and keep a MAP from original node -> its clone. On first sight create the clone and enqueue the
/// original; for every edge look up (or create) the neighbour's clone and link it. The map doubles as the visited set and
/// is what makes cycles terminate. O(V + E) time and space.
/// RUST. Two idioms. ARENA: nodes are indices into `Vec<Vec<usize>>`; cloning is allocating a new arena and a `Vec<Option<usize>>`
/// map: no lifetimes, no cycles, the idiomatic Rust answer. POINTER style: `Rc<Node>` with `RefCell<Vec<Rc<Node>>>` neighbours
/// (shown below, keyed by node value): `Rc` cycles are never freed (leak); real code would use `Weak` for back edges or
/// an arena. Mention this unprompted.
/// INTERVIEWER IS TESTING: using the map as the visited set, not cloning twice, and your ownership story for cycles.
fn clone_arena(adj: &[Vec<usize>], start: usize) -> (Vec<Vec<usize>>, Vec<Option<usize>>) {
    let mut map: Vec<Option<usize>> = vec![None; adj.len()];
    let mut out: Vec<Vec<usize>> = vec![];
    map[start] = Some(0);
    out.push(vec![]);
    let mut q = VecDeque::from([start]);
    while let Some(u) = q.pop_front() {
        let cu = map[u].unwrap();
        for &v in &adj[u] {
            let cv = match map[v] {
                Some(x) => x,
                None => {
                    map[v] = Some(out.len());
                    out.push(vec![]);
                    q.push_back(v);
                    out.len() - 1
                }
            };
            out[cu].push(cv);
        }
    }
    (out, map)
}
struct RcNode {
    val: i32,
    nbrs: RefCell<Vec<Rc<RcNode>>>,
}
fn clone_rc(start: &Rc<RcNode>) -> Rc<RcNode> {
    let mut map: HashMap<i32, Rc<RcNode>> = HashMap::new();
    let root = Rc::new(RcNode {
        val: start.val,
        nbrs: RefCell::new(vec![]),
    });
    map.insert(start.val, root.clone());
    let mut q = VecDeque::from([start.clone()]);
    while let Some(u) = q.pop_front() {
        let cu = map[&u.val].clone();
        for v in u.nbrs.borrow().iter() {
            let cv = match map.get(&v.val) {
                Some(c) => c.clone(),
                None => {
                    let c = Rc::new(RcNode {
                        val: v.val,
                        nbrs: RefCell::new(vec![]),
                    });
                    map.insert(v.val, c.clone());
                    q.push_back(v.clone());
                    c
                }
            };
            cu.nbrs.borrow_mut().push(cv);
        }
    }
    root
}
fn q3() {
    let mut rng = Rng::new(3);
    for _ in 0..CASES {
        let n = 1 + rng.below(8);
        let mut adj = vec![vec![]; n];
        for _ in 0..rng.below(14) {
            let (a, b) = (rng.below(n), rng.below(n));
            adj[a].push(b);
            adj[b].push(a);
        }
        let start = rng.below(n);
        let (clone, map) = clone_arena(&adj, start);
        // reachable set from start
        let mut seen = vec![false; n];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(u) = stack.pop() {
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    stack.push(v);
                }
            }
        }
        assert_eq!(clone.len(), seen.iter().filter(|&&s| s).count());
        for u in 0..n {
            assert_eq!(map[u].is_some(), seen[u]);
            if let Some(cu) = map[u] {
                let mapped: Vec<usize> = adj[u].iter().map(|&v| map[v].unwrap()).collect();
                assert_eq!(
                    clone[cu], mapped,
                    "neighbour lists must correspond under the map"
                );
            }
        }
    }
    // Rc version on the 4-cycle 1-2-3-4
    let nodes: Vec<Rc<RcNode>> = (1..=4)
        .map(|v| {
            Rc::new(RcNode {
                val: v,
                nbrs: RefCell::new(vec![]),
            })
        })
        .collect();
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        nodes[a].nbrs.borrow_mut().push(nodes[b].clone());
        nodes[b].nbrs.borrow_mut().push(nodes[a].clone());
    }
    let copy = clone_rc(&nodes[0]);
    assert!(!Rc::ptr_eq(&copy, &nodes[0]));
    let vals: Vec<i32> = copy.nbrs.borrow().iter().map(|n| n.val).collect();
    assert_eq!(vals, vec![2, 4]);
    assert!(
        copy.nbrs
            .borrow()
            .iter()
            .all(|n| !nodes.iter().any(|o| Rc::ptr_eq(o, n)))
    );
    // (the Rc cycles above are leaked at exit: demonstrates why real code prefers arenas or Weak back-references)
}

// ================================================================================================
/// Q23. FIND THE TOWN JUDGE (the judge trusts nobody and everyone else trusts the judge) and FIND CENTER OF STAR GRAPH (the node adjacent to all others).
///   n = 3, trust [[1,3],[2,3]] -> 3;   star edges [[1,2],[2,3],[4,2]] -> 2
///
/// APPROACH. Judge: this is a directed-graph degree question. `score[x] = in_degree - out_degree`; the judge is the node with score n - 1 (all others trust them and they trust nobody;
/// nobody else can reach n - 1). O(n + E), O(n). Brute force: test each candidate. Star: the centre appears in EVERY edge, so it is the common endpoint
/// of the first two edges: O(1). Lesson: look for a degree/invariant before building a traversal.
/// RUST. Signed scores (`Vec<i64>`) so `-=` cannot underflow; ids are 1-based. Intersect endpoints with simple comparisons, no sets needed.
/// INTERVIEWER IS TESTING: n = 1 with no trust edges (the lone person is the judge) and spotting the O(1) trick.
fn find_judge(n: usize, trust: &[(usize, usize)]) -> Option<usize> {
    let mut score = vec![0i64; n + 1];
    for &(a, b) in trust {
        score[a] -= 1;
        score[b] += 1;
    }
    (1..=n).find(|&i| score[i] == n as i64 - 1)
}
fn star_center(edges: &[(usize, usize)]) -> usize {
    let (a, b) = edges[0];
    if edges[1].0 == a || edges[1].1 == a {
        a
    } else {
        b
    }
}
fn q23() {
    let mut rng = Rng::new(23);
    for _ in 0..CASES {
        let n = 1 + rng.below(6);
        let mut trust: BTreeSet<(usize, usize)> = BTreeSet::new();
        for _ in 0..rng.below(10) {
            let (a, b) = (1 + rng.below(n), 1 + rng.below(n));
            if a != b {
                trust.insert((a, b));
            }
        }
        if rng.below(2) == 0 {
            let j = 1 + rng.below(n);
            trust.retain(|&(a, _)| a != j);
            trust.extend((1..=n).filter(|&i| i != j).map(|i| (i, j)));
        }
        let t: Vec<(usize, usize)> = trust.iter().copied().collect();
        let want = (1..=n).find(|&j| {
            t.iter().all(|&(a, _)| a != j)
                && (1..=n).filter(|&i| i != j).all(|i| t.contains(&(i, j)))
        });
        assert_eq!(find_judge(n, &t), want, "n={n} {t:?}");
        let m = 3 + rng.below(6);
        let c = 1 + rng.below(m);
        let mut edges: Vec<(usize, usize)> = (1..=m)
            .filter(|&i| i != c)
            .map(|i| if rng.below(2) == 0 { (c, i) } else { (i, c) })
            .collect();
        rng.shuffle(&mut edges);
        assert_eq!(star_center(&edges), c, "{edges:?}");
    }
    assert_eq!(find_judge(3, &[(1, 3), (2, 3)]), Some(3));
    assert_eq!(find_judge(1, &[]), Some(1));
    assert_eq!(find_judge(3, &[(1, 3), (2, 3), (3, 1)]), None);
    assert_eq!(star_center(&[(1, 2), (2, 3), (4, 2)]), 2);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q25", q25), ("Q3", q3), ("Q23", q23)];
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
    fn q25_checks() {
        q25();
    }
    #[test]
    fn q3_checks() {
        q3();
    }
    #[test]
    fn q23_checks() {
        q23();
    }

    // behaviour the header promises
    #[test]
    fn degree_tricks_on_the_classic_inputs() {
        assert_eq!(find_judge(2, &[(1, 2)]), Some(2));
        assert_eq!(find_judge(3, &[(1, 3), (2, 3), (3, 1)]), None);
        assert_eq!(star_center(&[(1, 2), (2, 3), (4, 2)]), 2);
    }
}
