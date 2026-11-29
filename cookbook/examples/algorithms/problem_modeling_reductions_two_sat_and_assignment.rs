//! RECIPE 6061 (algorithms): problem modeling by reduction: 2-SAT as strongly connected components, and assignment as the Hungarian algorithm and min-cost flow.
//! LEVEL: advanced
//! Use in: either/or constraints, matching workers to jobs at least total cost; interview and contest modeling.   Run: cargo run --release --example problem_modeling_reductions_two_sat_and_assignment
#![allow(dead_code)]
//!
//! Skiena's central advice (The Algorithm Design Manual, ch. 10 "modeling" and the catalog): you rarely invent an
//! algorithm; you RECOGNISE the problem as a known one in disguise and reduce to it. Each section states the reduction,
//! solves it with a small re-implemented classic, and checks against an independent oracle or known answer. The lead
//! file of the set, problem_modeling_reductions.rs, says more.
//!  (b) 2-SAT -> implication graph -> strongly connected components (iterative Tarjan; satisfiable iff no x shares a
//!      component with not-x). Verified against brute force on 1000 random formulas.
//!  (c) ASSIGNMENT -> min-cost bipartite matching: the Hungarian algorithm (O(n^3), potentials) AND min-cost flow by
//!      successive shortest paths; both equal brute force over all permutations for n <= 8.
//!
//! COMMON USES: 2-SAT in constraint solving, layout and configuration problems, and as the polynomial base case inside SAT
//! solvers; the assignment problem for matching workers to jobs, tracking (matching detections between video frames) and
//! resource allocation.
//!
//! THE SET: the reductions are split by topic, one file each. Sections keep their letters, so "(c)" means that section, in
//! whichever file holds it:
//!   problem_modeling_reductions                             (a) puzzles as shortest paths: water jugs, 8- and 15-puzzle
//!   problem_modeling_reductions_two_sat_and_assignment      (b) 2-SAT by SCC, (c) assignment: Hungarian and min-cost flow
//!   problem_modeling_reductions_bipartite_and_scheduling    (d) bipartite test with an odd cycle, (e) intervals and rooms
//!   problem_modeling_reductions_steiner_kadane_and_sorting  (f) Steiner tree, (g) Kadane, (h) sorting, the mini catalog
//! The generator a file needs starts at a fixed state: the one the earlier sections leave behind in the full run, so
//! the numbers printed stay as they were before the split.
//!
//! Read: The Algorithm Design Manual (Skiena), chapter 10 "How to Design Algorithms" / "Modeling", the war stories, and the catalog of algorithmic problems (Part II)
//! Read: https://en.wikipedia.org/wiki/2-satisfiability
//! Read: https://en.wikipedia.org/wiki/Hungarian_algorithm

use std::collections::VecDeque;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// ================================================================= (b) 2-SAT
/// Iterative Tarjan (minimal copy of recipe tarjan_scc); returns comp[v], numbered in emission (reverse topological) order.
fn tarjan_comp(adj: &[Vec<usize>]) -> Vec<usize> {
    const UN: usize = usize::MAX;
    let n = adj.len();
    let (mut index, mut low, mut comp) = (vec![UN; n], vec![0; n], vec![UN; n]);
    let (mut stack, mut next, mut ncomp) = (vec![], 0, 0);
    for root in 0..n {
        if index[root] != UN {
            continue;
        }
        let mut call = vec![(root, 0usize)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        while let Some(&(v, ei)) = call.last() {
            if ei < adj[v].len() {
                call.last_mut().unwrap().1 += 1;
                let w = adj[v][ei];
                if index[w] == UN {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    call.push((w, 0));
                } else if comp[w] == UN {
                    low[v] = low[v].min(index[w]); // w is still on the stack
                }
            } else {
                call.pop();
                if let Some(&(p, _)) = call.last() {
                    low[p] = low[p].min(low[v]);
                }
                if low[v] == index[v] {
                    while let Some(w) = stack.pop() {
                        comp[w] = ncomp;
                        if w == v {
                            break;
                        }
                    }
                    ncomp += 1;
                }
            }
        }
    }
    comp
}
/// Literal encoding: variable v true = 2v, false = 2v+1. Clause (a OR b).
fn two_sat(nvars: usize, clauses: &[(usize, usize)]) -> Option<Vec<bool>> {
    let mut adj = vec![vec![]; 2 * nvars];
    for &(a, b) in clauses {
        adj[a ^ 1].push(b); // not a -> b
        adj[b ^ 1].push(a); // not b -> a
    }
    let comp = tarjan_comp(&adj);
    let mut val = vec![false; nvars];
    for v in 0..nvars {
        if comp[2 * v] == comp[2 * v + 1] {
            return None;
        }
        val[v] = comp[2 * v] < comp[2 * v + 1]; // the literal later in topological order is made true
    }
    Some(val)
}
fn lit_true(l: usize, a: &[bool]) -> bool {
    a[l / 2] == l.is_multiple_of(2)
}

// ================================================================= (c) assignment
/// Hungarian algorithm (potentials), square cost matrix. Returns (cost, column for each row).
fn hungarian(a: &[Vec<i64>]) -> (i64, Vec<usize>) {
    let n = a.len();
    const INF: i64 = i64::MAX / 4;
    let (mut u, mut v, mut p, mut way) = (
        vec![0i64; n + 1],
        vec![0i64; n + 1],
        vec![0usize; n + 1],
        vec![0usize; n + 1],
    );
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let (mut minv, mut used) = (vec![INF; n + 1], vec![false; n + 1]);
        loop {
            used[j0] = true;
            let (i0, mut delta, mut j1) = (p[j0], INF, 0);
            for j in 1..=n {
                if !used[j] {
                    let cur = a[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut col = vec![0; n];
    for j in 1..=n {
        col[p[j] - 1] = j - 1;
    }
    (col.iter().enumerate().map(|(i, &j)| a[i][j]).sum(), col)
}
struct Mcmf {
    to: Vec<usize>,
    cap: Vec<i64>,
    cost: Vec<i64>,
    adj: Vec<Vec<usize>>,
}
impl Mcmf {
    fn new(n: usize) -> Self {
        Mcmf {
            to: vec![],
            cap: vec![],
            cost: vec![],
            adj: vec![vec![]; n],
        }
    }
    fn add(&mut self, a: usize, b: usize, cap: i64, cost: i64) {
        for (f, t, c, w) in [(a, b, cap, cost), (b, a, 0, -cost)] {
            self.adj[f].push(self.to.len());
            self.to.push(t);
            self.cap.push(c);
            self.cost.push(w);
        }
    }
    /// Successive shortest paths with Bellman-Ford (SPFA): returns (flow, cost).
    fn run(&mut self, s: usize, t: usize) -> (i64, i64) {
        let n = self.adj.len();
        let (mut flow, mut total) = (0, 0);
        loop {
            let (mut dist, mut prev_e) = (vec![i64::MAX; n], vec![usize::MAX; n]);
            let (mut inq, mut q) = (vec![false; n], VecDeque::from([s]));
            dist[s] = 0;
            while let Some(u) = q.pop_front() {
                inq[u] = false;
                for &e in &self.adj[u] {
                    let v = self.to[e];
                    if self.cap[e] > 0 && dist[u] + self.cost[e] < dist[v] {
                        dist[v] = dist[u] + self.cost[e];
                        prev_e[v] = e;
                        if !inq[v] {
                            inq[v] = true;
                            q.push_back(v);
                        }
                    }
                }
            }
            if dist[t] == i64::MAX {
                return (flow, total);
            }
            let (mut v, mut push) = (t, i64::MAX);
            while v != s {
                let e = prev_e[v];
                push = push.min(self.cap[e]);
                v = self.to[e ^ 1];
            }
            v = t;
            while v != s {
                let e = prev_e[v];
                self.cap[e] -= push;
                self.cap[e ^ 1] += push;
                v = self.to[e ^ 1];
            }
            flow += push;
            total += push * dist[t];
        }
    }
}
#[allow(clippy::needless_range_loop)] // the loops follow the indices of the recurrence
fn assign_by_flow(a: &[Vec<i64>]) -> i64 {
    let n = a.len();
    let mut g = Mcmf::new(2 * n + 2);
    let (s, t) = (2 * n, 2 * n + 1);
    for i in 0..n {
        g.add(s, i, 1, 0);
        g.add(n + i, t, 1, 0);
        for j in 0..n {
            g.add(i, n + j, 1, a[i][j]);
        }
    }
    let (flow, cost) = g.run(s, t);
    assert_eq!(flow, n as i64);
    cost
}
fn assign_brute(a: &[Vec<i64>]) -> i64 {
    fn go(a: &[Vec<i64>], row: usize, used: &mut Vec<bool>, acc: i64, best: &mut i64) {
        if row == a.len() {
            *best = (*best).min(acc);
            return;
        }
        for j in 0..a.len() {
            if !used[j] {
                used[j] = true;
                go(a, row + 1, used, acc + a[row][j], best);
                used[j] = false;
            }
        }
    }
    let mut best = i64::MAX;
    go(a, 0, &mut vec![false; a.len()], 0, &mut best);
    best
}

fn main() {
    // A fixed starting state: the one the earlier sections leave behind in the full run,
    // so the printed numbers stay as they were.
    let mut rng = Rng(0x449b_f9ce_196b_c034);

    // ---- (b) 2-SAT
    let (mut sat, mut unsat) = (0, 0);
    for _ in 0..1000 {
        let nv = 1 + rng.below(8) as usize;
        let m = 1 + rng.below(3 * nv as u64 + 1) as usize;
        let clauses: Vec<(usize, usize)> = (0..m)
            .map(|_| {
                (
                    rng.below(2 * nv as u64) as usize,
                    rng.below(2 * nv as u64) as usize,
                )
            })
            .collect();
        let brute = (0u32..1 << nv).any(|mask| {
            let a: Vec<bool> = (0..nv).map(|i| mask >> i & 1 == 1).collect();
            clauses
                .iter()
                .all(|&(x, y)| lit_true(x, &a) || lit_true(y, &a))
        });
        let got = two_sat(nv, &clauses);
        assert_eq!(got.is_some(), brute, "{nv} vars {clauses:?}");
        if let Some(a) = got {
            assert!(
                clauses
                    .iter()
                    .all(|&(x, y)| lit_true(x, &a) || lit_true(y, &a)),
                "assignment must satisfy"
            );
            sat += 1;
        } else {
            unsat += 1;
        }
    }
    println!(
        "== (b) 2-SAT via implication graph + SCC: 1000 random formulas agree with brute force ({sat} satisfiable, {unsat} not)"
    );
    assert!(sat > 100 && unsat > 100);

    // ---- (c) assignment
    for _ in 0..200 {
        let n = 1 + rng.below(8) as usize;
        let a: Vec<Vec<i64>> = (0..n)
            .map(|_| (0..n).map(|_| rng.below(100) as i64).collect())
            .collect();
        let (cost, col) = hungarian(&a);
        let mut seen = col.clone();
        seen.sort();
        assert_eq!(seen, (0..n).collect::<Vec<_>>(), "must be a permutation");
        assert_eq!(cost, assign_brute(&a));
        assert_eq!(cost, assign_by_flow(&a));
    }
    let big: Vec<Vec<i64>> = (0..150)
        .map(|_| (0..150).map(|_| rng.below(1000) as i64).collect())
        .collect();
    let (hc, _) = hungarian(&big);
    assert_eq!(hc, assign_by_flow(&big));
    println!(
        "== (c) assignment: Hungarian == min-cost flow == brute force on 200 matrices (n <= 8); n = 150: both give {hc}"
    );
    println!("all 2-SAT and assignment reductions verified");
}
