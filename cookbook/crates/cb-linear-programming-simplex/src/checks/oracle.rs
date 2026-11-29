//! The brute-force oracle: enumerate every vertex of the feasible region (every choice of n tight constraints among
//! the m rows and the n bounds x_j >= 0), keep the feasible ones, take the best. Plus the random small LPs it checks.

use crate::checks::Rng;
use crate::lp::Lp;

#[allow(clippy::needless_range_loop)] // Gaussian elimination reads as row and column indices
fn gauss_solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let p = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[p][col].abs() < 1e-10 {
            return None;
        }
        a.swap(col, p);
        b.swap(col, p);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            for c in col..n {
                let v = a[col][c];
                a[r][c] -= f * v;
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| a[i][j] * x[j]).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    Some(x)
}

/// Best objective over all vertices of {A x <= b, x >= 0}; None if no feasible vertex.
/// Only valid when the polytope is bounded (callers add a box row).
pub(crate) fn brute_force(lp: &Lp) -> Option<f64> {
    let n = lp.n();
    let mut rows: Vec<(Vec<f64>, f64)> = lp.a.iter().cloned().zip(lp.b.iter().cloned()).collect();
    for j in 0..n {
        let mut r = vec![0.0; n];
        r[j] = -1.0;
        rows.push((r, 0.0));
    }
    let total = rows.len();
    let mut best: Option<f64> = None;
    for mask in 0u32..(1 << total) {
        if mask.count_ones() as usize != n {
            continue;
        }
        let chosen: Vec<&(Vec<f64>, f64)> = (0..total)
            .filter(|i| mask >> i & 1 == 1)
            .map(|i| &rows[i])
            .collect();
        let a: Vec<Vec<f64>> = chosen.iter().map(|r| r.0.clone()).collect();
        let b: Vec<f64> = chosen.iter().map(|r| r.1).collect();
        if let Some(x) = gauss_solve(a, b)
            && lp.is_feasible(&x, 1e-7)
        {
            let v = lp.objective(&x);
            best = Some(best.map_or(v, |bv: f64| bv.max(v)));
        }
    }
    best
}

pub(crate) fn random_lp(rng: &mut Rng) -> Lp {
    let n = rng.range(2, 3) as usize;
    let m = rng.range(2, 4) as usize;
    let mut a: Vec<Vec<f64>> = (0..m)
        .map(|_| (0..n).map(|_| rng.range(-3, 4) as f64).collect())
        .collect();
    let mut b: Vec<f64> = (0..m).map(|_| rng.range(-2, 10) as f64).collect();
    a.push(vec![1.0; n]); // box row keeps the polytope bounded
    b.push(10.0);
    let c = (0..n).map(|_| rng.range(-3, 5) as f64).collect();
    Lp { a, b, c }
}
