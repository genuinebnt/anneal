//! PCA: the mean, the covariance, two eigensolvers (cyclic Jacobi for every pair, power iteration with deflation for
//! the top few), the fitted `Pca`, and the reconstruction error of a subspace.

use crate::Rng;
use crate::linalg::{Vecs, apply, dist2, dot, norm2, sub};

pub(crate) fn mean_of(xs: &[Vec<f64>]) -> Vec<f64> {
    let mut m = vec![0.0; xs[0].len()];
    for x in xs {
        m.iter_mut()
            .zip(x)
            .for_each(|(a, b)| *a += b / xs.len() as f64);
    }
    m
}

/// Population covariance (divide by n) of already centred rows.
pub(crate) fn covariance(centred: &[Vec<f64>]) -> Vecs {
    let d = centred[0].len();
    let mut c = vec![vec![0.0; d]; d];
    for x in centred {
        for i in 0..d {
            for j in 0..d {
                c[i][j] += x[i] * x[j] / centred.len() as f64;
            }
        }
    }
    c
}

/// Cyclic Jacobi for a symmetric matrix: repeatedly rotate in the (p,q) plane to zero a[p][q]. Returns eigenvalues (descending)
/// and the matching eigenvectors as ROWS.
fn jacobi(sym: &[Vec<f64>]) -> (Vec<f64>, Vecs) {
    let n = sym.len();
    let mut a: Vecs = sym.to_vec();
    let mut v: Vecs = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect(); // rows = eigenvectors
    let scale: f64 = sym.iter().map(|r| norm2(r)).sum::<f64>().sqrt().max(1e-300);
    for _sweep in 0..60 {
        let off: f64 = (0..n)
            .flat_map(|i| (0..n).filter(move |&j| j != i).map(move |j| (i, j)))
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        if off.sqrt() <= 1e-13 * scale {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q].abs() <= 1e-300 {
                    continue;
                }
                // angle that zeroes a[p][q]; t is the smaller root of t^2 + 2 theta t - 1 = 0, the numerically stable choice
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c * x - s * y;
                    row[q] = s * x + c * y;
                }
                for j in 0..n {
                    let (x, y) = (a[p][j], a[q][j]);
                    a[p][j] = c * x - s * y;
                    a[q][j] = s * x + c * y;
                    let (x, y) = (v[p][j], v[q][j]);
                    v[p][j] = c * x - s * y;
                    v[q][j] = s * x + c * y;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    (
        order.iter().map(|&i| a[i][i]).collect(),
        order.iter().map(|&i| v[i].clone()).collect(),
    )
}

/// Top-r eigenpairs by power iteration, deflating after each one.
pub(crate) fn power_iteration(
    sym: &[Vec<f64>],
    r: usize,
    iters: usize,
    rng: &mut Rng,
) -> (Vec<f64>, Vecs) {
    let n = sym.len();
    let (mut vals, mut vecs): (Vec<f64>, Vecs) = (vec![], vec![]);
    for _ in 0..r {
        let mut v = rng.gauss_vec(n);
        for _ in 0..iters {
            let mut w = apply(sym, &v);
            // deflation by projection: remove directions already found (stable, no need to modify the matrix)
            for u in &vecs {
                let p = dot(&w, u);
                w.iter_mut().zip(u).for_each(|(x, y)| *x -= p * y);
            }
            let nw = norm2(&w).sqrt();
            v = w.into_iter().map(|x| x / nw).collect();
        }
        vals.push(dot(&v, &apply(sym, &v)));
        vecs.push(v);
    }
    (vals, vecs)
}
pub(crate) struct Pca {
    pub(crate) mean: Vec<f64>,
    pub(crate) values: Vec<f64>,
    /// principal directions as rows, largest variance first
    pub(crate) axes: Vecs,
}

impl Pca {
    pub(crate) fn fit(xs: &[Vec<f64>]) -> Pca {
        let mean = mean_of(xs);
        let centred: Vecs = xs.iter().map(|x| sub(x, &mean)).collect();
        let (values, axes) = jacobi(&covariance(&centred));
        Pca { mean, values, axes }
    }
    pub(crate) fn transform(&self, x: &[f64]) -> Vec<f64> {
        apply(&self.axes, &sub(x, &self.mean))
    }
    pub(crate) fn transform_all(&self, xs: &[Vec<f64>]) -> Vecs {
        xs.iter().map(|x| self.transform(x)).collect()
    }
}

/// Mean squared error of projecting centred data onto the span of the orthonormal rows `basis` and back.
pub(crate) fn reconstruction_mse(xs: &[Vec<f64>], mean: &[f64], basis: &[Vec<f64>]) -> f64 {
    let d = mean.len();
    xs.iter()
        .map(|x| {
            let c = sub(x, mean);
            let mut back = vec![0.0; d];
            for axis in basis {
                let p = dot(axis, &c);
                back.iter_mut().zip(axis).for_each(|(b, a)| *b += p * a);
            }
            dist2(&c, &back)
        })
        .sum::<f64>()
        / xs.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacobi_finds_the_eigenpairs_of_a_known_matrix() {
        // [[2, 1], [1, 2]] has eigenvalues 3 and 1, along (1, 1) and (1, -1)
        let (vals, vecs) = jacobi(&[vec![2.0, 1.0], vec![1.0, 2.0]]);
        assert!((vals[0] - 3.0).abs() < 1e-12 && (vals[1] - 1.0).abs() < 1e-12);
        assert!((vecs[0][0].abs() - 0.5f64.sqrt()).abs() < 1e-12);
        assert!(
            (vecs[0][0] - vecs[0][1]).abs() < 1e-12,
            "the top axis is (1, 1) up to sign"
        );
    }

    #[test]
    fn pca_of_points_on_a_line_keeps_one_axis_and_reconstructs_exactly() {
        let xs: Vecs = (0..10)
            .map(|i| vec![i as f64, 2.0 * i as f64 + 1.0])
            .collect();
        let pca = Pca::fit(&xs);
        assert!(pca.values[1].abs() < 1e-12, "no variance off the line");
        assert!(reconstruction_mse(&xs, &pca.mean, &pca.axes[..1]) < 1e-20);
        assert_eq!(pca.transform(&pca.mean), vec![0.0, 0.0]);
    }
}
