//! Change points in the mean of a series, under an L2 cost and a penalty `beta` per change.
//!
//! - [`pelt`]: optimal partitioning with pruning. Exact for an additive cost, and close to linear time.
//! - [`optimal_partition_quadratic`]: the same dynamic program without pruning, O(n^2), the oracle.
//! - [`binseg`]: greedy binary segmentation, the baseline.
//! - [`objective`]: the cost of a given set of change points.

fn prefix(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let (mut s1, mut s2) = (vec![0.0], vec![0.0]);
    for &v in x {
        s1.push(s1.last().unwrap() + v);
        s2.push(s2.last().unwrap() + v * v);
    }
    (s1, s2)
}
fn l2_cost(p: &(Vec<f64>, Vec<f64>), a: usize, b: usize) -> f64 {
    let (s, q, n) = (p.0[b] - p.0[a], p.1[b] - p.1[a], (b - a) as f64);
    q - s * s / n
}
/// Optimal partitioning with pruning. F[t] = min over s < t of F[s] + cost(s,t) + beta, F[0] = -beta.
pub fn pelt(x: &[f64], beta: f64) -> (f64, Vec<usize>) {
    let n = x.len();
    let p = prefix(x);
    let mut f = vec![0.0; n + 1];
    f[0] = -beta;
    let mut last = vec![0usize; n + 1];
    let mut cand = vec![0usize];
    for t in 1..=n {
        let (best, arg) = cand
            .iter()
            .map(|&s| (f[s] + l2_cost(&p, s, t) + beta, s))
            .fold((f64::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a });
        f[t] = best;
        last[t] = arg;
        cand.retain(|&s| f[s] + l2_cost(&p, s, t) <= f[t]); // pruning rule (valid because cost is additive: K = 0)
        cand.push(t);
    }
    let mut cps = vec![];
    let mut t = n;
    while last[t] != 0 {
        t = last[t];
        cps.push(t);
    }
    cps.reverse();
    (f[n], cps)
}
/// The objective of the optimal partition by the full O(n^2) dynamic program: the oracle for [`pelt`].
pub(crate) fn optimal_partition_quadratic(x: &[f64], beta: f64) -> f64 {
    let n = x.len();
    let p = prefix(x);
    let mut f = vec![0.0; n + 1];
    f[0] = -beta;
    for t in 1..=n {
        f[t] = (0..t)
            .map(|s| f[s] + l2_cost(&p, s, t) + beta)
            .fold(f64::INFINITY, f64::min);
    }
    f[n]
}
/// Greedy binary segmentation: split where the cost drops most, while the gain beats `beta`.
pub(crate) fn binseg(x: &[f64], beta: f64, min_size: usize) -> Vec<usize> {
    let p = prefix(x);
    let mut out = vec![];
    fn rec(
        p: &(Vec<f64>, Vec<f64>),
        lo: usize,
        hi: usize,
        beta: f64,
        min_size: usize,
        out: &mut Vec<usize>,
    ) {
        if hi - lo < 2 * min_size {
            return;
        }
        let whole = l2_cost(p, lo, hi);
        let (gain, t) = (lo + min_size..=hi - min_size)
            .map(|t| (whole - l2_cost(p, lo, t) - l2_cost(p, t, hi), t))
            .fold((f64::NEG_INFINITY, 0), |a, b| if b.0 > a.0 { b } else { a });
        if gain > beta {
            out.push(t);
            rec(p, lo, t, beta, min_size, out);
            rec(p, t, hi, beta, min_size, out);
        }
    }
    rec(&p, 0, x.len(), beta, min_size, &mut out);
    out.sort();
    out
}
/// Total L2 cost of the segments that `cps` cuts `x` into, plus `beta` per change point.
pub(crate) fn objective(x: &[f64], cps: &[usize], beta: f64) -> f64 {
    let p = prefix(x);
    let mut bounds = vec![0];
    bounds.extend_from_slice(cps);
    bounds.push(x.len());
    bounds
        .windows(2)
        .map(|w| l2_cost(&p, w[0], w[1]))
        .sum::<f64>()
        + beta * cps.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pelt_and_binseg_find_one_clean_step() {
        let x: Vec<f64> = (0..60).map(|i| if i < 25 { 0.0 } else { 4.0 }).collect();
        let (obj, cps) = pelt(&x, 5.0);
        assert_eq!(cps, vec![25]);
        assert!(
            (obj - 5.0).abs() < 1e-9,
            "both segments are flat: only the penalty is left"
        );
        assert_eq!(binseg(&x, 5.0, 2), vec![25]);
        assert!((objective(&x, &cps, 5.0) - obj).abs() < 1e-9);
    }

    #[test]
    fn pelt_matches_the_quadratic_program() {
        let x: Vec<f64> = (0..80)
            .map(|i| ((i * 13) % 7) as f64 + if i > 40 { 6.0 } else { 0.0 })
            .collect();
        let (fp, _) = pelt(&x, 8.0);
        assert!((fp - optimal_partition_quadratic(&x, 8.0)).abs() < 1e-7);
    }
}
