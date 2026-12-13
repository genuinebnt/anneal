//! Fitting: non-negative least squares for the weights, rank correlation to judge a model, q-error, and the correlation exponent.
use crate::engine::{FEATURES, Query};
use crate::model::Stats;

/// Fit weights `w >= 0` minimising `sum_i ((x_i . w - t_i) / t_i)^2`, the *relative* error, so that a query that takes a microsecond counts as
/// much as one that takes a second. Coordinate descent on the normal equations, with each feature column scaled to unit length first.
///
/// A weight is clamped at zero because a cost cannot be negative: unconstrained least squares on correlated counters happily returns a
/// negative price for a hash probe and a huge positive one for a build, which fits the data and ranks plans nonsensically elsewhere.
pub fn fit_weights(rows: &[([f64; FEATURES], f64)]) -> [f64; FEATURES] {
    let m = rows.len();
    let mut a: Vec<[f64; FEATURES]> = Vec::with_capacity(m);
    let mut t: Vec<f64> = Vec::with_capacity(m);
    for (x, time) in rows {
        let scale = 1.0 / time.max(1e-9);
        let mut r = [0.0; FEATURES];
        for j in 0..FEATURES {
            r[j] = x[j] * scale;
        }
        a.push(r);
        t.push(time * scale); // = 1
    }
    let col_norm: Vec<f64> = (0..FEATURES).map(|j| a.iter().map(|r| r[j] * r[j]).sum::<f64>().sqrt()).collect();
    for r in a.iter_mut() {
        for j in 0..FEATURES {
            if col_norm[j] > 0.0 {
                r[j] /= col_norm[j];
            }
        }
    }
    let mut w = [0.0f64; FEATURES];
    let mut resid: Vec<f64> = t.clone(); // t - A w, with w = 0
    for _ in 0..20_000 {
        let mut moved = 0.0f64;
        for j in 0..FEATURES {
            if col_norm[j] == 0.0 {
                continue;
            }
            // the best value of w[j] with the others fixed: the residual with column j added back, projected on column j (unit length)
            let dot: f64 = a.iter().zip(&resid).map(|(r, e)| r[j] * (e + r[j] * w[j])).sum();
            let new = dot.max(0.0);
            let d = new - w[j];
            if d != 0.0 {
                for (r, e) in a.iter().zip(resid.iter_mut()) {
                    *e -= r[j] * d;
                }
                w[j] = new;
                moved = moved.max(d.abs());
            }
        }
        if moved < 1e-12 {
            break;
        }
    }
    let mut out = [0.0; FEATURES];
    for j in 0..FEATURES {
        out[j] = if col_norm[j] > 0.0 { w[j] / col_norm[j] } else { 0.0 };
    }
    out
}

/// Mean absolute relative error of predictions against measurements.
pub fn mape(pred: &[f64], actual: &[f64]) -> f64 {
    pred.iter().zip(actual).map(|(p, a)| ((p - a) / a.max(1e-9)).abs()).sum::<f64>() / pred.len().max(1) as f64
}

fn ranks(v: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap());
    let mut r = vec![0.0; v.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && v[idx[j + 1]] == v[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0;
        for &k in &idx[i..=j] {
            r[k] = avg;
        }
        i = j + 1;
    }
    r
}

/// Spearman rank correlation of two equally long lists: 1 means the model orders plans exactly as the measurements do.
pub fn spearman(a: &[f64], b: &[f64]) -> f64 {
    let (ra, rb) = (ranks(a), ranks(b));
    let n = a.len() as f64;
    let (ma, mb) = (ra.iter().sum::<f64>() / n, rb.iter().sum::<f64>() / n);
    let cov: f64 = ra.iter().zip(&rb).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f64 = ra.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f64 = rb.iter().map(|y| (y - mb).powi(2)).sum();
    if va == 0.0 || vb == 0.0 { 0.0 } else { cov / (va * vb).sqrt() }
}

/// `max(est/actual, actual/est)`, with at least one row on each side: 1 is a perfect estimate, 10 is off by a factor of ten in either direction.
pub fn q_error(est: f64, actual: f64) -> f64 {
    let (e, a) = (est.max(1.0), actual.max(1.0));
    (e / a).max(a / e)
}

/// One executed query's lesson for the correlation exponent: its two single-column selectivities and the fraction of rows that really passed both.
#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub sel_x: f64,
    pub sel_y: f64,
    pub actual: f64,
}

pub fn observe(st: &Stats, q: &Query, actual_rows: usize) -> Observation {
    Observation { sel_x: st.sel_x(q), sel_y: st.sel_y(q), actual: actual_rows as f64 / st.nr as f64 }
}

/// Learn how much the second predicate narrows the first. The estimate is `sel_x * sel_y^alpha`: `alpha = 1` is independence, `alpha = 0` means the
/// y predicate adds nothing once x is applied (the columns move together). Choose the `alpha` in `[0, 1]` that minimises the squared log error over
/// the executed queries.
pub fn fit_alpha(obs: &[Observation]) -> f64 {
    let floor = 0.5 / 10_000.0; // a selectivity of nothing would have an infinite log error
    let mut best = (f64::INFINITY, 1.0);
    for i in 0..=200 {
        let a = i as f64 / 200.0;
        let err: f64 = obs
            .iter()
            .map(|o| {
                let est = (o.sel_x * o.sel_y.max(floor).powf(a)).min(o.sel_x).max(floor);
                (est.ln() - o.actual.max(floor).ln()).powi(2)
            })
            .sum();
        if err < best.0 {
            best = (err, a);
        }
    }
    best.1
}
