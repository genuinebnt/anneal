//! The data: a flat row-major matrix, three seeded generators (gaussian clusters, a uniform cube, and a low-dimensional
//! cube embedded in a high-dimensional space), squared L2, and the exact top-k that every recall is measured against.

use std::cmp::Ordering;

use crate::Rng;

#[derive(Clone)]
pub(crate) struct Mat {
    pub(crate) n: usize,
    pub(crate) dim: usize,
    pub(crate) v: Vec<f32>,
}

impl Mat {
    pub(crate) fn row(&self, i: usize) -> &[f32] {
        &self.v[i * self.dim..(i + 1) * self.dim]
    }
    /// First `n` rows and the rest, so that data and queries come from ONE generator call (same distribution).
    pub(crate) fn split(self, n: usize) -> (Mat, Mat) {
        let dim = self.dim;
        let (a, b) = self.v.split_at(n * dim);
        (
            Mat {
                n,
                dim,
                v: a.to_vec(),
            },
            Mat {
                n: self.n - n,
                dim,
                v: b.to_vec(),
            },
        )
    }
}
pub(crate) fn clusters(
    n: usize,
    dim: usize,
    k: usize,
    centre_scale: f32,
    noise: f32,
    rng: &mut Rng,
) -> Mat {
    let centres: Vec<f32> = (0..k * dim).map(|_| rng.gauss() * centre_scale).collect();
    let mut v = Vec::with_capacity(n * dim);
    for _ in 0..n {
        let c = rng.below(k);
        v.extend((0..dim).map(|d| centres[c * dim + d] + rng.gauss() * noise));
    }
    Mat { n, dim, v }
}
pub(crate) fn uniform(n: usize, dim: usize, rng: &mut Rng) -> Mat {
    Mat {
        n,
        dim,
        v: (0..n * dim)
            .map(|_| rng.unit() as f32 * 2.0 - 1.0)
            .collect(),
    }
}

/// `latent`-dimensional uniform cube embedded in `dim` dimensions by a random linear map with ORTHONORMAL columns (an isometry),
/// so the ambient dimension is `dim` but the geometry is exactly that of the cube.
pub(crate) fn manifold(n: usize, dim: usize, latent: usize, rng: &mut Rng) -> Mat {
    let mut basis: Vec<Vec<f32>> = Vec::with_capacity(latent);
    while basis.len() < latent {
        let mut v: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        for b in &basis {
            let p: f32 = v.iter().zip(b).map(|(x, y)| x * y).sum();
            v.iter_mut().zip(b).for_each(|(x, y)| *x -= p * y);
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 1e-3 {
            v.iter_mut().for_each(|x| *x /= norm);
            basis.push(v);
        }
    }
    let mut out = Vec::with_capacity(n * dim);
    for _ in 0..n {
        let z: Vec<f32> = (0..latent).map(|_| rng.unit() as f32 * 2.0 - 1.0).collect();
        out.extend((0..dim).map(|d| (0..latent).map(|j| basis[j][d] * z[j]).sum::<f32>()));
    }
    Mat { n, dim, v: out }
}

/// Squared Euclidean distance.
pub(crate) fn l2(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

/// An `f32` with a total order (`total_cmp`), so distances can go in a `BinaryHeap`.
#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) struct F(pub(crate) f32);
impl Eq for F {}
impl PartialOrd for F {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for F {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// (squared distance, id), nearest first, ties by id.
pub(crate) type Hits = Vec<(f32, u32)>;
pub(crate) fn sort_hits(v: &mut Hits) {
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
}
pub(crate) fn exact_topk(q: &[f32], data: &Mat, k: usize) -> Hits {
    let mut v: Hits = (0..data.n)
        .map(|i| (l2(q, data.row(i)), i as u32))
        .collect();
    sort_hits(&mut v);
    v.truncate(k);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_the_rows_in_order() {
        let m = Mat {
            n: 3,
            dim: 2,
            v: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        };
        let (a, b) = m.split(2);
        assert_eq!((a.n, b.n), (2, 1));
        assert_eq!(a.row(1), &[3.0, 4.0]);
        assert_eq!(b.row(0), &[5.0, 6.0]);
    }

    #[test]
    fn exact_topk_is_nearest_first_and_breaks_ties_by_id() {
        let data = Mat {
            n: 4,
            dim: 1,
            v: vec![2.0, -1.0, 1.0, 5.0],
        };
        let hits = exact_topk(&[0.0], &data, 3);
        assert_eq!(hits, vec![(1.0, 1), (1.0, 2), (4.0, 0)]);
    }

    #[test]
    fn a_manifold_keeps_the_distances_of_its_latent_cube() {
        // the embedding is an isometry, so every row has a norm no larger than the latent cube's diagonal
        let m = manifold(200, 16, 2, &mut Rng::new(3));
        let diag = 2f32.sqrt();
        assert!((0..m.n).all(|i| l2(m.row(i), &[0.0; 16]).sqrt() <= diag + 1e-4));
    }
}
