//! The small linear algebra every part uses, in f64 throughout: this crate verifies identities, it is not about kernel
//! speed. Vectors and linear maps stored as lists of rows, random orthonormal rows, and exact k-NN with its recall.

use crate::Rng;

pub(crate) type Vecs = Vec<Vec<f64>>;
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
pub(crate) fn norm2(a: &[f64]) -> f64 {
    dot(a, a)
}
pub(crate) fn dist2(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}
pub(crate) fn sub(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}
pub(crate) fn topk(q: &[f64], data: &[Vec<f64>], k: usize) -> Vec<usize> {
    let mut v: Vec<(f64, usize)> = data
        .iter()
        .enumerate()
        .map(|(i, x)| (dist2(q, x), i))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v.into_iter().take(k).map(|p| p.1).collect()
}
pub(crate) fn recall(got: &[usize], truth: &[usize]) -> f64 {
    got.iter().filter(|x| truth.contains(x)).count() as f64 / truth.len() as f64
}
pub(crate) fn mean_recall(queries: &[Vec<f64>], data: &[Vec<f64>], truth: &[Vec<usize>]) -> f64 {
    queries
        .iter()
        .zip(truth)
        .map(|(q, t)| recall(&topk(q, data, t.len()), t))
        .sum::<f64>()
        / queries.len() as f64
}

// ---------- linear maps as row lists ----------
pub(crate) fn apply(m: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    m.iter().map(|row| dot(row, x)).collect()
}
pub(crate) fn apply_all(m: &[Vec<f64>], xs: &[Vec<f64>]) -> Vecs {
    xs.iter().map(|x| apply(m, x)).collect()
}

/// Largest |(W W^T - I)_ij|: zero when the rows of W are orthonormal.
pub(crate) fn orthonormality_error(rows: &[Vec<f64>]) -> f64 {
    let mut worst = 0.0f64;
    for (i, a) in rows.iter().enumerate() {
        for (j, b) in rows.iter().enumerate() {
            worst = worst.max((dot(a, b) - if i == j { 1.0 } else { 0.0 }).abs());
        }
    }
    worst
}

/// Random orthonormal rows (Gram-Schmidt on gaussian vectors, applied twice for numerical safety).
pub(crate) fn random_orthonormal(k: usize, d: usize, rng: &mut Rng) -> Vecs {
    assert!(k <= d);
    let mut rows: Vecs = vec![];
    while rows.len() < k {
        let mut v = rng.gauss_vec(d);
        for _ in 0..2 {
            for r in &rows {
                let p = dot(&v, r);
                v.iter_mut().zip(r).for_each(|(x, y)| *x -= p * y);
            }
        }
        let n = norm2(&v).sqrt();
        if n > 1e-6 {
            v.iter_mut().for_each(|x| *x /= n);
            rows.push(v);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_orthonormal_rows_are_orthonormal_even_for_a_full_square() {
        let rows = random_orthonormal(16, 16, &mut Rng::new(4));
        assert!(orthonormality_error(&rows) < 1e-12);
    }

    #[test]
    fn topk_breaks_ties_by_index_and_recall_counts_the_overlap() {
        let data = vec![vec![1.0], vec![-1.0], vec![3.0]];
        assert_eq!(topk(&[0.0], &data, 2), vec![0, 1]);
        assert_eq!(recall(&[0, 2], &[0, 1]), 0.5);
    }
}
