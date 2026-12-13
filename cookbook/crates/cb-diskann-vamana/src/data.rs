//! A dataset: vectors in a Gaussian mixture, so there is cluster structure like real embeddings, plus exact ground truth.
use crate::{Rng, l2};

pub struct Mat {
    pub n: usize,
    pub dim: usize,
    pub v: Vec<f32>,
}

impl Mat {
    pub fn row(&self, i: usize) -> &[f32] {
        &self.v[i * self.dim..(i + 1) * self.dim]
    }
}

/// `n` vectors of dimension `dim` around `clusters` random centres (centre spread 4, cluster spread 1).
pub fn clustered(n: usize, dim: usize, clusters: usize, seed: u64) -> Mat {
    let mut r = Rng(seed ^ 0xC1);
    let centres: Vec<f32> = (0..clusters * dim).map(|_| r.normal() * 4.0).collect();
    let mut v = Vec::with_capacity(n * dim);
    for _ in 0..n {
        let c = r.below(clusters);
        for d in 0..dim {
            v.push(centres[c * dim + d] + r.normal());
        }
    }
    Mat { n, dim, v }
}

/// Queries drawn like the data (the same mixture, new draws).
pub fn queries(base_seed: u64, n: usize, dim: usize, clusters: usize, qseed: u64) -> Mat {
    // regenerate the same centres, then draw fresh points
    let mut r = Rng(base_seed ^ 0xC1);
    let centres: Vec<f32> = (0..clusters * dim).map(|_| r.normal() * 4.0).collect();
    let mut q = Rng(qseed ^ 0x77);
    let mut v = Vec::with_capacity(n * dim);
    for _ in 0..n {
        let c = q.below(clusters);
        for d in 0..dim {
            v.push(centres[c * dim + d] + q.normal());
        }
    }
    Mat { n, dim, v }
}

/// The `k` nearest vectors of `q` by exhaustive scan, nearest first.
pub fn exact_knn(data: &Mat, q: &[f32], k: usize) -> Vec<u32> {
    let mut d: Vec<(f32, u32)> = (0..data.n).map(|i| (l2(q, data.row(i)), i as u32)).collect();
    let nth = k.min(d.len() - 1);
    d.select_nth_unstable_by(nth, |a, b| a.0.total_cmp(&b.0));
    let mut top: Vec<(f32, u32)> = d[..k.min(d.len())].to_vec();
    top.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    top.into_iter().map(|x| x.1).collect()
}

/// The fraction of the true top-k that the answer contains.
pub fn recall(truth: &[u32], got: &[u32]) -> f64 {
    let t: std::collections::HashSet<u32> = truth.iter().copied().collect();
    got.iter().filter(|g| t.contains(g)).count() as f64 / truth.len() as f64
}
