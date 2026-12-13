//! Estimator 5: ridge regression of ln(true cardinality) on a featurisation of the query, solved with the normal
//! equations and hand-written Gaussian elimination: a linear stand-in for the hidden layers of an MSCN.

use crate::classic::{est_histjoin, est_independence};
use crate::query::Query;
use crate::schema::{CAST, Db, FCOLS, MCOMP, MKEY, NT, PERSON, TITLE};
use crate::stats::Stats;

pub(crate) fn features(db: &Db, s: &Stats, q: &Query) -> Vec<f64> {
    let mut f = vec![1.0];
    f.extend((0..NT).map(|t| q.has(t) as u8 as f64));
    f.push(q.edges().len() as f64);
    f.push((est_independence(s, q) + 1.0).ln());
    f.push((est_histjoin(db, s, q) + 1.0).ln());
    f.extend(
        FCOLS
            .iter()
            .map(|&(t, c)| q.pred(t, c).map_or(0.0, |p| s.sel(p).max(1e-9).ln())),
    );
    // Interaction features (hand-written hidden units): does the predicate pair follow the correlation in the data?
    let kg = match (q.pred(TITLE, 1), q.pred(TITLE, 3)) {
        (Some(k), Some(g)) => (k.lo == k.hi && g.lo == g.hi && g.lo == k.lo * 3 % 20) as u8 as f64,
        _ => 0.0,
    };
    let rg = match (q.pred(PERSON, 1), q.pred(CAST, 2)) {
        (Some(g), Some(r)) => {
            (g.lo == g.hi && r.lo >= g.lo * 6 && r.hi <= g.lo * 6 + 5) as u8 as f64
        }
        _ => 0.0,
    };
    let k0 = q
        .pred(TITLE, 1)
        .map_or(0.0, |p| (p.lo <= 0 && p.hi >= 0) as u8 as f64);
    f.extend([
        kg,
        rg,
        k0,
        k0 * q.has(CAST) as u8 as f64,
        k0 * q.has(MCOMP) as u8 as f64,
        k0 * q.has(MKEY) as u8 as f64,
    ]);
    f
}

/// Solve (X^T X + lambda I) w = X^T y by Gaussian elimination with partial pivoting; the bias term is not regularised.
pub(crate) fn ridge(xs: &[Vec<f64>], ys: &[f64], lambda: f64) -> Vec<f64> {
    let n = xs[0].len();
    let mut a = vec![vec![0.0; n + 1]; n];
    for (x, &y) in xs.iter().zip(ys) {
        for i in 0..n {
            for j in 0..n {
                a[i][j] += x[i] * x[j];
            }
            a[i][n] += x[i] * y;
        }
    }
    (1..n).for_each(|i| a[i][i] += lambda);
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| a[i][c].abs().partial_cmp(&a[j][c].abs()).unwrap())
            .unwrap();
        a.swap(c, p);
        for r in 0..n {
            if r != c && a[c][c].abs() > 1e-12 {
                let m = a[r][c] / a[c][c];
                for k in c..=n {
                    a[r][k] -= m * a[c][k];
                }
            }
        }
    }
    (0..n)
        .map(|i| {
            if a[i][i].abs() > 1e-12 {
                a[i][n] / a[i][i]
            } else {
                0.0
            }
        })
        .collect()
}

/// The learned estimator: one weight per feature of [`features`].
pub struct Model(Vec<f64>);

impl Model {
    /// A model with these weights (from [`ridge`]).
    pub(crate) fn new(weights: Vec<f64>) -> Model {
        Model(weights)
    }
    pub(crate) fn est(&self, db: &Db, s: &Stats, q: &Query) -> f64 {
        let z: f64 = features(db, s, q)
            .iter()
            .zip(&self.0)
            .map(|(x, w)| x * w)
            .sum();
        (z.exp() - 1.0).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ridge_recovers_the_weights_of_noise_free_data() {
        let w = [2.0, -1.0, 0.5];
        let xs: Vec<Vec<f64>> = (0..50)
            .map(|i| vec![1.0, i as f64, (i * i % 7) as f64])
            .collect();
        let ys: Vec<f64> = xs
            .iter()
            .map(|x| x.iter().zip(&w).map(|(a, b)| a * b).sum())
            .collect();
        let got = ridge(&xs, &ys, 1e-9);
        for (g, w) in got.iter().zip(w) {
            assert!((g - w).abs() < 1e-6, "{got:?}");
        }
    }
}
