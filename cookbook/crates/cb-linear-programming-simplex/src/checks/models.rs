//! Models 1 to 3: the diet problem (>= rows, so phase 1 runs), max-flow as an LP against Edmonds-Karp, and bipartite
//! matching, whose LP has only 0/1 vertices.

use std::collections::VecDeque;

use crate::checks::Rng;
use crate::checks::basics::check_certificates;
use crate::checks::oracle::brute_force;
use crate::lp::{Lp, close};
use crate::simplex::{Rule, solve};

pub fn diet() {
    // foods: bread, milk, cheese, potato, fish; nutrients: calories, protein, calcium (all must reach a minimum)
    let cost = [2.0, 3.5, 8.0, 1.5, 11.0];
    let nutrients = [
        [90.0, 120.0, 106.0, 77.0, 190.0],
        [3.0, 8.0, 7.0, 2.0, 22.0],
        [20.0, 285.0, 200.0, 10.0, 15.0],
    ];
    let need = [2000.0, 55.0, 800.0];
    // min cost.x s.t. N x >= need  ->  max -cost.x s.t. -N x <= -need, plus x_j <= 10 servings
    let mut a: Vec<Vec<f64>> = nutrients
        .iter()
        .map(|r| r.iter().map(|v| -v).collect())
        .collect();
    let mut b: Vec<f64> = need.iter().map(|v| -v).collect();
    for j in 0..5 {
        let mut r = vec![0.0; 5];
        r[j] = 1.0;
        a.push(r);
        b.push(10.0);
    }
    let lp = Lp {
        a,
        b,
        c: cost.iter().map(|c| -c).collect(),
    };
    let s = solve(&lp, Rule::Bland).optimal().expect("diet is feasible");
    check_certificates(&lp, &s);
    println!(
        "diet: cheapest plan costs {:.3}, servings {:?}",
        -s.obj,
        s.x.iter()
            .map(|v| (v * 100.0).round() / 100.0)
            .collect::<Vec<_>>()
    );
    println!(
        "  shadow prices (cost per extra unit of nutrient): calories {:.4}, protein {:.4}, calcium {:.4}",
        s.y[0], s.y[1], s.y[2]
    );
    assert!(close(-s.obj, -brute_force(&lp).unwrap()));
    for (i, row) in nutrients.iter().enumerate() {
        let got: f64 = row.iter().zip(&s.x).map(|(a, x)| a * x).sum();
        assert!(got >= need[i] - 1e-6);
    }
}

// ---------- model 2: max flow as an LP ----------
fn edmonds_karp(n: usize, cap: &mut [Vec<i64>], s: usize, t: usize) -> i64 {
    let mut flow = 0;
    loop {
        let mut prev = vec![usize::MAX; n];
        prev[s] = s;
        let mut q = VecDeque::from([s]);
        while let Some(u) = q.pop_front() {
            for v in 0..n {
                if prev[v] == usize::MAX && cap[u][v] > 0 {
                    prev[v] = u;
                    q.push_back(v);
                }
            }
        }
        if prev[t] == usize::MAX {
            return flow;
        }
        let mut bott = i64::MAX;
        let mut v = t;
        while v != s {
            bott = bott.min(cap[prev[v]][v]);
            v = prev[v];
        }
        v = t;
        while v != s {
            cap[prev[v]][v] -= bott;
            cap[v][prev[v]] += bott;
            v = prev[v];
        }
        flow += bott;
    }
}

pub(crate) fn maxflow_lp(rng: &mut Rng) -> usize {
    let mut total_edges = 0;
    for _ in 0..300 {
        let n = rng.range(4, 7) as usize;
        let (s, t) = (0, n - 1);
        let mut edges: Vec<(usize, usize, i64)> = vec![];
        for u in 0..n {
            for v in 0..n {
                if u != v && v != s && u != t && rng.chance(2, 5) {
                    edges.push((u, v, rng.range(1, 6)));
                }
            }
        }
        total_edges += edges.len();
        let e = edges.len();
        if e == 0 {
            continue;
        }
        // variables: flow on each edge. rows: f_e <= cap_e ; conservation at inner nodes as <= 0 and >= 0
        let mut a: Vec<Vec<f64>> = vec![];
        let mut b: Vec<f64> = vec![];
        for (i, &(_, _, c)) in edges.iter().enumerate() {
            let mut r = vec![0.0; e];
            r[i] = 1.0;
            a.push(r);
            b.push(c as f64);
        }
        for v in 1..n - 1 {
            let mut r = vec![0.0; e];
            for (i, &(u, w, _)) in edges.iter().enumerate() {
                if w == v {
                    r[i] += 1.0;
                }
                if u == v {
                    r[i] -= 1.0;
                }
            }
            a.push(r.iter().map(|x| -x).collect());
            b.push(0.0);
            a.push(r);
            b.push(0.0);
        }
        let c: Vec<f64> = edges
            .iter()
            .map(|&(u, _, _)| if u == s { 1.0 } else { 0.0 })
            .collect();
        let lp = Lp { a, b, c };
        let got = solve(&lp, Rule::Bland)
            .optimal()
            .expect("flow LP is feasible (zero flow) and bounded")
            .obj;
        let mut cap = vec![vec![0i64; n]; n];
        for &(u, v, c) in &edges {
            cap[u][v] += c;
        }
        let want = edmonds_karp(n, &mut cap, s, t);
        assert!(
            close(got, want as f64),
            "LP flow {got} vs Edmonds-Karp {want}"
        );
    }
    println!("max-flow as LP: 300 random networks ({total_edges} edges) match Edmonds-Karp");
    total_edges
}

// ---------- model 3: bipartite matching LP is integral ----------
fn kuhn(adj: &[Vec<usize>], r: usize) -> usize {
    fn try_k(u: usize, adj: &[Vec<usize>], seen: &mut [bool], mate: &mut [Option<usize>]) -> bool {
        for &v in &adj[u] {
            if !seen[v] {
                seen[v] = true;
                if mate[v].is_none() || try_k(mate[v].unwrap(), adj, seen, mate) {
                    mate[v] = Some(u);
                    return true;
                }
            }
        }
        false
    }
    let mut mate = vec![None; r];
    (0..adj.len())
        .filter(|&u| try_k(u, adj, &mut vec![false; r], &mut mate))
        .count()
}

#[allow(clippy::needless_range_loop)] // the loops follow the edge matrix's indices
pub(crate) fn matching_lp(rng: &mut Rng) {
    let mut fractional_seen = 0;
    for _ in 0..300 {
        let (l, r) = (rng.range(2, 5) as usize, rng.range(2, 5) as usize);
        let mut edges = vec![];
        let mut adj = vec![vec![]; l];
        for u in 0..l {
            for v in 0..r {
                if rng.chance(1, 2) {
                    edges.push((u, v));
                    adj[u].push(v);
                }
            }
        }
        if edges.is_empty() {
            continue;
        }
        let mut a = vec![];
        for u in 0..l {
            a.push(
                edges
                    .iter()
                    .map(|&(x, _)| (x == u) as i32 as f64)
                    .collect::<Vec<_>>(),
            );
        }
        for v in 0..r {
            a.push(
                edges
                    .iter()
                    .map(|&(_, y)| (y == v) as i32 as f64)
                    .collect::<Vec<_>>(),
            );
        }
        let lp = Lp {
            a: a.clone(),
            b: vec![1.0; l + r],
            c: vec![1.0; edges.len()],
        };
        let s = solve(&lp, Rule::Bland).optimal().unwrap();
        assert!(close(s.obj, kuhn(&adj, r) as f64));
        // the constraint matrix is totally unimodular, so every vertex is 0/1
        for &x in &s.x {
            if x.abs() > 1e-7 && (x - 1.0).abs() > 1e-7 {
                fractional_seen += 1;
            }
        }
    }
    assert_eq!(
        fractional_seen, 0,
        "bipartite matching polytope has integral vertices"
    );
    println!(
        "matching LP: 300 random bipartite graphs, optimum == Kuhn, every returned vertex is 0/1 (total unimodularity)"
    );
}
