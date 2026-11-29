//! Model 4's checks: branch and bound on 0/1 knapsack against a DP, and on assignment against every permutation.

use crate::branch_and_bound::{BnB, branch_and_bound};
use crate::checks::Rng;
use crate::lp::{Lp, close};

fn knapsack_dp(v: &[i64], w: &[i64], cap: i64) -> i64 {
    let mut dp = vec![0i64; cap as usize + 1];
    for (&vi, &wi) in v.iter().zip(w) {
        for c in (wi..=cap).rev() {
            dp[c as usize] = dp[c as usize].max(dp[(c - wi) as usize] + vi);
        }
    }
    dp[cap as usize]
}

pub(crate) fn knapsack_bnb(rng: &mut Rng) -> (usize, u64) {
    let (mut nodes_total, mut brute_nodes) = (0, 0u64);
    for _ in 0..200 {
        let n = rng.range(5, 10) as usize;
        let v: Vec<i64> = (0..n).map(|_| rng.range(1, 30)).collect();
        let w: Vec<i64> = (0..n).map(|_| rng.range(1, 15)).collect();
        let cap = rng.range(5, 40);
        let mut a = vec![w.iter().map(|&x| x as f64).collect::<Vec<_>>()];
        let mut b = vec![cap as f64];
        for j in 0..n {
            let mut r = vec![0.0; n];
            r[j] = 1.0; // 0/1 items
            a.push(r);
            b.push(1.0);
        }
        let lp = Lp {
            a,
            b,
            c: v.iter().map(|&x| x as f64).collect(),
        };
        let mut st = BnB {
            best: None,
            nodes: 0,
        };
        branch_and_bound(&lp, &mut st);
        let (obj, x) = st.best.expect("zero items is always feasible");
        assert!(
            close(obj, knapsack_dp(&v, &w, cap) as f64),
            "B&B knapsack vs DP"
        );
        let weight: f64 = x.iter().zip(&w).map(|(x, &w)| x * w as f64).sum();
        assert!(weight <= cap as f64 + 1e-9 && x.iter().all(|&v| v == 0.0 || v == 1.0));
        nodes_total += st.nodes;
        brute_nodes += 1u64 << n;
    }
    println!(
        "0/1 knapsack B&B: 200 instances == DP; {nodes_total} LP nodes vs {brute_nodes} subsets for brute force"
    );
    (nodes_total, brute_nodes)
}

fn permutations(n: usize, cur: &mut Vec<usize>, used: &mut Vec<bool>, f: &mut dyn FnMut(&[usize])) {
    if cur.len() == n {
        f(cur);
        return;
    }
    for i in 0..n {
        if !used[i] {
            used[i] = true;
            cur.push(i);
            permutations(n, cur, used, f);
            cur.pop();
            used[i] = false;
        }
    }
}

pub(crate) fn assignment_bnb(rng: &mut Rng) {
    for _ in 0..100 {
        let n = rng.range(3, 5) as usize;
        let cost: Vec<Vec<i64>> = (0..n)
            .map(|_| (0..n).map(|_| rng.range(1, 20)).collect())
            .collect();
        // x[i*n+j] = 1 if worker i takes job j. equality as two inequalities.
        let mut a = vec![];
        let mut b = vec![];
        for i in 0..n {
            let row: Vec<f64> = (0..n * n).map(|k| (k / n == i) as i32 as f64).collect();
            a.push(row.iter().map(|v| -v).collect());
            b.push(-1.0);
            a.push(row);
            b.push(1.0);
        }
        for j in 0..n {
            let col: Vec<f64> = (0..n * n).map(|k| (k % n == j) as i32 as f64).collect();
            a.push(col.iter().map(|v| -v).collect());
            b.push(-1.0);
            a.push(col);
            b.push(1.0);
        }
        let c: Vec<f64> = (0..n * n).map(|k| -(cost[k / n][k % n] as f64)).collect();
        let lp = Lp { a, b, c };
        let mut st = BnB {
            best: None,
            nodes: 0,
        };
        branch_and_bound(&lp, &mut st);
        let (obj, _) = st.best.expect("a perfect matching exists");
        let mut best = i64::MAX;
        permutations(n, &mut vec![], &mut vec![false; n], &mut |p| {
            best = best.min(p.iter().enumerate().map(|(i, &j)| cost[i][j]).sum());
        });
        assert!(close(-obj, best as f64), "assignment B&B vs brute force");
        assert!(
            st.nodes <= 5,
            "LP is integral, so the root should already be optimal (nodes {})",
            st.nodes
        );
    }
    println!(
        "assignment: 100 random cost matrices == brute-force permutations, root LP integral (no branching needed)"
    );
}
