//! RECIPE 622 (interview): union-find: connected components, Graph Valid Tree, Redundant Connection, Accounts Merge, Evaluate Division.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; answering "are these connected?" while edges keep arriving.   Run: cargo run --release --example graphs_and_union_find_questions
//! COMMON USES: phone screens and on-sites (NeetCode / Blind 75 / Grind 75 style), clustering, account and record merging, connectivity.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the graphs set below shares one numbering)
//! Q14. Number of Connected Components and Graph Valid Tree. [Medium] [asked: very common]
//! Q15. Redundant Connection (union-find). [Medium] [asked: very common]
//! Q16. Accounts Merge (union-find over strings). [Medium] [asked: common]
//! Q17. Evaluate Division (weighted union-find). [Medium] [asked: common]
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
//! OMITTED ON PURPOSE (these are the learner's own exercises elsewhere): topological sort / Kahn's algorithm, Course Schedule I/II,
//! Alien Dictionary, cycle detection in dependency graphs, critical path and longest path in a task DAG. (Cycle detection in
//! UNDIRECTED graphs appears only as union-find: Redundant Connection and Graph Valid Tree.)
//!
//! GRAPH CHECKLIST (say it first in the interview): is it directed? weighted (non-negative? negative?) ? connected? how big are V
//! and E? "shortest" with unit edges -> BFS; non-negative weights -> Dijkstra; at most k edges -> Bellman-Ford rounds; "are these
//! connected" with merges -> union-find; implicit states (locks, words, boards) -> BFS over generated neighbours.

use std::collections::{BTreeMap, BTreeSet, HashMap};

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

// ================================================================================================
/// Q14. NUMBER OF CONNECTED COMPONENTS in an undirected graph, and GRAPH VALID TREE (are n nodes and these edges a tree?).
///   n=5, [[0,1],[1,2],[3,4]] -> 2 components;   n=5, [[0,1],[0,2],[0,3],[1,4]] -> tree;   [[0,1],[1,2],[2,3],[1,3],[1,4]] -> not a tree
///
/// APPROACH. Components: DFS/BFS flood from each unvisited node, or union-find (`components = n - successful unions`), O(V + E) /
/// O((V + E) alpha). Valid tree: a tree on n nodes has EXACTLY n - 1 edges and is connected (equivalently acyclic and connected). With
/// union-find: any edge whose endpoints are already joined is a cycle -> false; at the end require a single component. Check
/// `edges.len() == n - 1` first for a free early exit.
/// RUST. `Uf::union` returns a bool precisely so cycle detection is one `if !uf.union(a, b) { return false }`. Careful with `n - 1`
/// when `n == 0` (usize underflow): treat n == 0 separately.
/// INTERVIEWER IS TESTING: the n - 1 edge fact, and picking union-find when edges arrive incrementally.
fn count_components(n: usize, edges: &[(usize, usize)]) -> usize {
    let mut uf = Uf::new(n);
    for &(a, b) in edges {
        uf.union(a, b);
    }
    uf.comps
}
fn valid_tree(n: usize, edges: &[(usize, usize)]) -> bool {
    if n == 0 || edges.len() != n - 1 {
        return false;
    }
    let mut uf = Uf::new(n);
    edges.iter().all(|&(a, b)| uf.union(a, b)) && uf.comps == 1
}
fn q14() {
    let mut rng = Rng::new(14);
    for _ in 0..CASES {
        let n = 1 + rng.below(7);
        let edges: Vec<(usize, usize)> = (0..rng.below(8))
            .map(|_| (rng.below(n), rng.below(n)))
            .filter(|(a, b)| a != b)
            .collect();
        // oracle: transitive closure by Floyd-Warshall on a reachability matrix
        let mut reach = vec![vec![false; n]; n];
        (0..n).for_each(|i| reach[i][i] = true);
        for &(a, b) in &edges {
            reach[a][b] = true;
            reach[b][a] = true;
        }
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    reach[i][j] |= reach[i][k] && reach[k][j];
                }
            }
        }
        let comps = (0..n).filter(|&i| (0..i).all(|j| !reach[i][j])).count();
        assert_eq!(count_components(n, &edges), comps, "{edges:?}");
        // a graph is a tree iff connected with n-1 distinct edges; duplicate edges would make union() fail, matching "cycle"
        let distinct: BTreeSet<(usize, usize)> =
            edges.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
        let tree = comps == 1 && edges.len() == n - 1 && distinct.len() == edges.len();
        assert_eq!(valid_tree(n, &edges), tree, "{edges:?}");
    }
    assert_eq!(count_components(5, &[(0, 1), (1, 2), (3, 4)]), 2);
    assert!(valid_tree(5, &[(0, 1), (0, 2), (0, 3), (1, 4)]));
    assert!(!valid_tree(5, &[(0, 1), (1, 2), (2, 3), (1, 3), (1, 4)]));
    assert!(valid_tree(1, &[]));
}

// ================================================================================================
/// Q15. REDUNDANT CONNECTION. A tree of n nodes (1..n) had ONE extra edge added; given the edges, return the edge that can be removed so the
/// result is a tree. If several qualify, return the one that appears LAST in the input.
///   [[1,2],[1,3],[2,3]] -> [2,3];   [[1,2],[2,3],[3,4],[1,4],[1,5]] -> [1,4]
///
/// APPROACH. Process edges in order with union-find; the first edge whose endpoints are ALREADY connected closes the cycle and is the answer
/// (it is the last edge of the cycle in input order). O(n alpha(n)). Brute force: for each edge from the end, remove it and test whether the
/// remainder is a tree, O(n^2). Directed variant (Redundant Connection II) needs in-degree reasoning: not covered here.
/// RUST. Node ids are 1-based: size the union-find `n + 1`. Return `Option<(usize, usize)>` (None for input without a cycle).
/// INTERVIEWER IS TESTING: why the first cycle-closing edge in input order is also the last candidate that is removable.
fn redundant_connection(edges: &[(usize, usize)]) -> Option<(usize, usize)> {
    let mut uf = Uf::new(edges.len() + 2);
    edges.iter().copied().find(|&(a, b)| !uf.union(a, b))
}
fn q15() {
    let mut rng = Rng::new(15);
    for _ in 0..CASES {
        let n = 3 + rng.below(6);
        let mut edges: Vec<(usize, usize)> = (2..=n).map(|v| (1 + rng.below(v - 1), v)).collect(); // random tree on 1..=n
        let extra = loop {
            let (a, b) = (1 + rng.below(n), 1 + rng.below(n));
            if a != b
                && !edges
                    .iter()
                    .any(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a))
            {
                break (a, b);
            }
        };
        edges.push(extra);
        rng.shuffle(&mut edges);
        let want = (0..edges.len()).rev().find(|&skip| {
            let rest: Vec<(usize, usize)> = edges
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != skip)
                .map(|(_, &e)| e)
                .collect();
            let relabelled: Vec<(usize, usize)> =
                rest.iter().map(|&(a, b)| (a - 1, b - 1)).collect();
            valid_tree(n, &relabelled)
        });
        let got = redundant_connection(&edges);
        assert_eq!(
            got.map(|e| edges.iter().rposition(|&x| x == e).unwrap()),
            want,
            "{edges:?}"
        );
    }
    assert_eq!(
        redundant_connection(&[(1, 2), (1, 3), (2, 3)]),
        Some((2, 3))
    );
    assert_eq!(
        redundant_connection(&[(1, 2), (2, 3), (3, 4), (1, 4), (1, 5)]),
        Some((1, 4))
    );
    assert_eq!(redundant_connection(&[(1, 2), (2, 3)]), None);
}

// ================================================================================================
/// Q16. ACCOUNTS MERGE. Each account is a name plus a list of emails. Two accounts belong to the same person if they share ANY email. Merge them:
/// output each person once as name followed by their SORTED unique emails.
///   [["John","a","b"],["John","a","c"],["Mary","m"],["John","x"]] -> [["John","a","b","c"],["John","x"],["Mary","m"]]
///
/// APPROACH. Treat accounts as nodes; the first time an email is seen record its owner, and when it appears again UNION the two accounts.
/// Afterwards group emails by the root of their owner, sort each group, prepend the name. O(N L alpha + total log) for sorting. DFS over an
/// email graph is equivalent. Brute force: repeatedly merge any two sets that intersect until stable.
/// RUST. `HashMap<&str, usize>` email -> first account (borrow the strings; no cloning until output). Group with `BTreeMap<usize, BTreeSet<&str>>`
/// so sorting and dedup are free. Final order of people is by root: normalise (sort) before comparing in tests.
/// INTERVIEWER IS TESTING: choosing accounts (not emails) as union-find nodes and not merging by NAME (names collide between different people).
fn accounts_merge(accounts: &[(String, Vec<String>)]) -> Vec<(String, Vec<String>)> {
    let mut uf = Uf::new(accounts.len());
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (i, (_, emails)) in accounts.iter().enumerate() {
        for e in emails {
            match owner.get(e.as_str()) {
                Some(&j) => {
                    uf.union(i, j);
                }
                None => {
                    owner.insert(e, i);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for (i, (_, emails)) in accounts.iter().enumerate() {
        let root = uf.find(i);
        groups
            .entry(root)
            .or_default()
            .extend(emails.iter().map(String::as_str));
    }
    let mut out: Vec<(String, Vec<String>)> = groups
        .into_iter()
        .map(|(root, set)| {
            (
                accounts[root].0.clone(),
                set.into_iter().map(String::from).collect(),
            )
        })
        .collect();
    out.sort();
    out
}
fn accounts_oracle(accounts: &[(String, Vec<String>)]) -> BTreeSet<Vec<String>> {
    let mut sets: Vec<BTreeSet<String>> = accounts
        .iter()
        .map(|(_, e)| e.iter().cloned().collect())
        .collect();
    loop {
        let pair = (0..sets.len()).find_map(|i| {
            (i + 1..sets.len())
                .find(|&j| !sets[i].is_disjoint(&sets[j]))
                .map(|j| (i, j))
        });
        match pair {
            Some((i, j)) => {
                let other = sets.remove(j);
                sets[i].extend(other);
            }
            None => break,
        }
    }
    sets.into_iter().map(|s| s.into_iter().collect()).collect()
}
fn q16() {
    let mut rng = Rng::new(16);
    for _ in 0..CASES {
        let n = rng.below(7);
        let accounts: Vec<(String, Vec<String>)> = (0..n)
            .map(|_| {
                let emails: Vec<String> = (0..1 + rng.below(3))
                    .map(|_| format!("e{}", rng.below(8)))
                    .collect();
                ("Name".to_string(), emails)
            })
            .collect();
        let got: BTreeSet<Vec<String>> = accounts_merge(&accounts)
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        assert_eq!(got, accounts_oracle(&accounts), "{accounts:?}");
    }
    let s = |x: &str| x.to_string();
    let acc = vec![
        (s("John"), vec![s("a"), s("b")]),
        (s("John"), vec![s("a"), s("c")]),
        (s("Mary"), vec![s("m")]),
        (s("John"), vec![s("x")]),
    ];
    let merged = accounts_merge(&acc);
    assert_eq!(merged.len(), 3);
    assert!(merged.contains(&(s("John"), vec![s("a"), s("b"), s("c")])));
    assert!(merged.contains(&(s("John"), vec![s("x")])));
}

// ================================================================================================
/// Q17. EVALUATE DIVISION. Given equations `a / b = value` and queries `x / y`, answer each query (-1.0 if undetermined).
///   a/b = 2, b/c = 3; queries a/c -> 6, b/a -> 0.5, a/e -> -1, a/a -> 1, x/x -> -1 (x unknown)
///
/// APPROACH. Variables are nodes, an equation is an edge with weight `value` (and reverse weight `1/value`). A query is the product of weights along any
/// path: DFS/BFS per query, O(Q (V + E)); or Floyd-Warshall on the ratios, O(V^3). WEIGHTED UNION-FIND: keep `w[x]` = x / parent[x];
/// `find` with path compression multiplies weights up to the root so `w[x]` = x / root; query `a / b = w[a] / w[b]` if the roots match.
/// Union of `a / b = v` links roots with `w[ra] = v * w[b] / w[a]`. Near-constant per operation.
/// RUST. Map names to ids with `HashMap<&str, usize>` using the entry API (`let n = ids.len(); *ids.entry(s).or_insert(n)`). Compare floats with an
/// epsilon in tests. The recursive `find` mutates `w[x]` after the recursive call returns: read `p[x]` into a local first.
/// INTERVIEWER IS TESTING: modelling ratios as a graph, unknown variables, and float comparison.
struct WeightedUf {
    p: Vec<usize>,
    w: Vec<f64>,
}
impl WeightedUf {
    fn new(n: usize) -> Self {
        WeightedUf {
            p: (0..n).collect(),
            w: vec![1.0; n],
        }
    }
    fn find(&mut self, x: usize) -> usize {
        let parent = self.p[x];
        if parent != x {
            let root = self.find(parent);
            self.w[x] *= self.w[parent]; // x/parent * parent/root
            self.p[x] = root;
        }
        self.p[x]
    }
    fn union(&mut self, a: usize, b: usize, v: f64) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.p[ra] = rb;
            self.w[ra] = v * self.w[b] / self.w[a];
        }
    }
    fn ratio(&mut self, a: usize, b: usize) -> Option<f64> {
        (self.find(a) == self.find(b)).then(|| self.w[a] / self.w[b])
    }
}
fn calc_equation(equations: &[(&str, &str, f64)], queries: &[(&str, &str)]) -> Vec<f64> {
    let mut ids: HashMap<&str, usize> = HashMap::new();
    for &(a, b, _) in equations {
        for s in [a, b] {
            let n = ids.len();
            ids.entry(s).or_insert(n);
        }
    }
    let mut uf = WeightedUf::new(ids.len());
    for &(a, b, v) in equations {
        uf.union(ids[a], ids[b], v);
    }
    queries
        .iter()
        .map(|&(a, b)| match (ids.get(a), ids.get(b)) {
            (Some(&x), Some(&y)) => uf.ratio(x, y).unwrap_or(-1.0),
            _ => -1.0,
        })
        .collect()
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn q17() {
    let mut rng = Rng::new(17);
    let names = ["a", "b", "c", "d", "e", "f", "g"];
    for _ in 0..CASES {
        let truth: Vec<f64> = (0..names.len())
            .map(|_| (1 + rng.below(6)) as f64)
            .collect();
        let eqs: Vec<(&str, &str, f64)> = (0..rng.below(7))
            .map(|_| {
                let (i, j) = (rng.below(5), rng.below(5));
                (names[i], names[j], truth[i] / truth[j])
            })
            .collect();
        // oracle: closure over the variables that appear, by repeated multiplication (Floyd-Warshall on ratios)
        let mut known = [[None::<f64>; 7]; 7];
        for i in 0..7 {
            known[i][i] = None;
        }
        let mut present = [false; 7];
        for &(a, b, v) in &eqs {
            let (i, j) = (
                names.iter().position(|&x| x == a).unwrap(),
                names.iter().position(|&x| x == b).unwrap(),
            );
            present[i] = true;
            present[j] = true;
            known[i][j] = Some(v);
            known[j][i] = Some(1.0 / v);
        }
        for i in 0..7 {
            if present[i] {
                known[i][i] = Some(1.0);
            }
        }
        for k in 0..7 {
            for i in 0..7 {
                for j in 0..7 {
                    if known[i][j].is_none()
                        && let (Some(x), Some(y)) = (known[i][k], known[k][j])
                    {
                        known[i][j] = Some(x * y);
                    }
                }
            }
        }
        let queries: Vec<(&str, &str)> = (0..4)
            .map(|_| (names[rng.below(7)], names[rng.below(7)]))
            .collect();
        let got = calc_equation(&eqs, &queries);
        for (q, g) in queries.iter().zip(got) {
            let (i, j) = (
                names.iter().position(|&x| x == q.0).unwrap(),
                names.iter().position(|&x| x == q.1).unwrap(),
            );
            match known[i][j] {
                Some(v) => assert!((g - v).abs() < 1e-9, "{eqs:?} {q:?}: {g} vs {v}"),
                None => assert_eq!(g, -1.0, "{eqs:?} {q:?}"),
            }
        }
    }
    let got = calc_equation(
        &[("a", "b", 2.0), ("b", "c", 3.0)],
        &[("a", "c"), ("b", "a"), ("a", "e"), ("a", "a"), ("x", "x")],
    );
    assert_eq!(got, vec![6.0, 0.5, -1.0, 1.0, -1.0]);
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q14", q14), ("Q15", q15), ("Q16", q16), ("Q17", q17)];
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
    fn q14_checks() {
        q14();
    }
    #[test]
    fn q15_checks() {
        q15();
    }
    #[test]
    fn q16_checks() {
        q16();
    }
    #[test]
    fn q17_checks() {
        q17();
    }

    // behaviour the header promises
    #[test]
    fn weighted_union_find_answers_unknowns_with_minus_one() {
        let got = calc_equation(
            &[("a", "b", 2.0), ("b", "c", 3.0)],
            &[("a", "c"), ("x", "x")],
        );
        assert_eq!(got, vec![6.0, -1.0]);
    }
}
