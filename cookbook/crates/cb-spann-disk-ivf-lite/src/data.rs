//! The data: a matrix of vectors, three generators of different shape (separated or noisy clusters, uniform, and a
//! low-dimensional manifold), and the exact top-k every recall is measured against.

use crate::{Rng, l2};

pub(crate) struct Mat {
    pub(crate) n: usize,
    pub(crate) dim: usize,
    pub(crate) v: Vec<f32>,
}

impl Mat {
    pub(crate) fn row(&self, i: usize) -> &[f32] {
        &self.v[i * self.dim..(i + 1) * self.dim]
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
pub(crate) fn anisotropic(n: usize, dim: usize, latent: usize, rng: &mut Rng) -> Mat {
    let w: Vec<f32> = (0..dim * latent)
        .map(|i| rng.gauss() / (1.0 + (i % latent) as f32 * 0.5))
        .collect();
    let mut v = Vec::with_capacity(n * dim);
    for _ in 0..n {
        let z: Vec<f32> = (0..latent).map(|_| rng.gauss()).collect();
        v.extend((0..dim).map(|d| {
            (0..latent).map(|j| w[d * latent + j] * z[j]).sum::<f32>() + rng.gauss() * 0.05
        }));
    }
    Mat { n, dim, v }
}

pub(crate) fn exact_topk(q: &[f32], data: &Mat, k: usize) -> Vec<u32> {
    let mut v: Vec<(f32, u32)> = (0..data.n)
        .map(|i| (l2(q, data.row(i)), i as u32))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v.into_iter().take(k).map(|p| p.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_topk_returns_the_nearest_first_and_a_point_finds_itself() {
        let data = clusters(300, 8, 5, 3.0, 0.5, &mut Rng::new(1));
        let top = exact_topk(data.row(17), &data, 5);
        assert_eq!(top[0], 17);
        let d: Vec<f32> = top
            .iter()
            .map(|&i| l2(data.row(17), data.row(i as usize)))
            .collect();
        assert!(d.windows(2).all(|w| w[0] <= w[1]));
    }
}
