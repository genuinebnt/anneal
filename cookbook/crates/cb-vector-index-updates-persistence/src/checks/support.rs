//! What the checks share: recall against a ground truth, an exact top-k oracle, and clustered test data.

use std::collections::BTreeMap;

use crate::util::{Rng, l2, sort_pairs};

pub(crate) fn recall(approx: &[u64], exact: &[u64]) -> f64 {
    if exact.is_empty() {
        return 1.0;
    }
    approx.iter().filter(|a| exact.contains(a)).count() as f64 / exact.len() as f64
}
pub(crate) fn exact_topk(q: &[f32], items: &BTreeMap<u64, Vec<f32>>, k: usize) -> Vec<(f32, u64)> {
    let mut v: Vec<(f32, u64)> = items.iter().map(|(id, x)| (l2(q, x), *id)).collect();
    sort_pairs(&mut v);
    v.truncate(k);
    v
}
pub(crate) fn clustered(n: usize, dim: usize, k: usize, rng: &mut Rng) -> Vec<Vec<f32>> {
    let centres: Vec<Vec<f32>> = (0..k)
        .map(|_| (0..dim).map(|_| rng.gauss() * 2.0).collect())
        .collect();
    (0..n)
        .map(|_| {
            centres[rng.below(k)]
                .iter()
                .map(|c| c + rng.gauss() * 1.6)
                .collect()
        })
        .collect()
}
