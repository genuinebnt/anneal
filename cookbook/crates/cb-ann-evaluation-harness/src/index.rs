//! The index interface the harness sweeps, and two indexes behind it: brute force, and IVF-Flat (k-means cells,
//! probe the `effort` nearest ones).

use crate::Rng;
use crate::data::{Hits, Mat, exact_topk, l2, sort_hits};

/// Everything the harness needs from an index. One query-time knob (`effort`) is enough for every index here; `efforts` lists the sweep.
/// The trait is object safe, so the harness holds `Box<dyn AnnIndex>` and a new index needs no harness change.
pub(crate) trait AnnIndex {
    fn name(&self) -> &'static str;
    fn efforts(&self) -> Vec<usize>;
    /// Returns up to k hits (nearest first) and the number of vector-vector distance computations spent.
    fn search(&self, data: &Mat, q: &[f32], k: usize, effort: usize) -> (Hits, usize);
    /// Bytes held by the index ON TOP OF the raw vectors.
    fn extra_bytes(&self) -> usize;
}

pub(crate) struct Brute;
impl AnnIndex for Brute {
    fn name(&self) -> &'static str {
        "brute"
    }
    fn efforts(&self) -> Vec<usize> {
        vec![0]
    }
    fn search(&self, data: &Mat, q: &[f32], k: usize, _effort: usize) -> (Hits, usize) {
        (exact_topk(q, data, k), data.n)
    }
    fn extra_bytes(&self) -> usize {
        0
    }
}

/// IVF-Flat: k-means cells; probe the `effort` nearest cells and scan them.
pub(crate) struct IvfLite {
    cents: Mat,
    lists: Vec<Vec<u32>>,
}

impl IvfLite {
    pub(crate) fn build(data: &Mat, nlist: usize, iters: usize, rng: &mut Rng) -> Self {
        // distinct starting rows (partial Fisher-Yates)
        let mut ids: Vec<usize> = (0..data.n).collect();
        for i in 0..nlist {
            ids.swap(i, i + rng.below(data.n - i));
        }
        let dim = data.dim;
        let mut cents = Mat {
            n: nlist,
            dim,
            v: ids[..nlist]
                .iter()
                .flat_map(|&i| data.row(i).to_vec())
                .collect(),
        };
        let nearest = |c: &Mat, x: &[f32]| {
            (0..c.n)
                .min_by(|&a, &b| l2(x, c.row(a)).total_cmp(&l2(x, c.row(b))))
                .unwrap()
        };
        for _ in 0..iters {
            let (mut sum, mut cnt) = (vec![0.0f32; nlist * dim], vec![0usize; nlist]);
            for i in 0..data.n {
                let c = nearest(&cents, data.row(i));
                cnt[c] += 1;
                sum[c * dim..(c + 1) * dim]
                    .iter_mut()
                    .zip(data.row(i))
                    .for_each(|(s, x)| *s += x);
            }
            for c in 0..nlist {
                if cnt[c] > 0 {
                    for d in 0..dim {
                        cents.v[c * dim + d] = sum[c * dim + d] / cnt[c] as f32;
                    }
                }
            }
        }
        let mut lists = vec![vec![]; nlist];
        for i in 0..data.n {
            lists[nearest(&cents, data.row(i))].push(i as u32);
        }
        IvfLite { cents, lists }
    }
}

impl AnnIndex for IvfLite {
    fn name(&self) -> &'static str {
        "ivf-lite"
    }
    fn efforts(&self) -> Vec<usize> {
        [1, 2, 4, 8, 16, 32, self.cents.n]
            .into_iter()
            .filter(|&e| e <= self.cents.n)
            .collect()
    }
    fn search(&self, data: &Mat, q: &[f32], k: usize, effort: usize) -> (Hits, usize) {
        let order = exact_topk(q, &self.cents, effort);
        let mut hits = vec![];
        for &(_, c) in &order {
            hits.extend(
                self.lists[c as usize]
                    .iter()
                    .map(|&i| (l2(q, data.row(i as usize)), i)),
            );
        }
        // the centroid ranking is part of the query cost: nlist distance computations, whatever nprobe is
        let cost = self.cents.n + hits.len();
        sort_hits(&mut hits);
        hits.truncate(k);
        (hits, cost)
    }
    fn extra_bytes(&self) -> usize {
        self.cents.v.len() * 4 + self.lists.iter().map(|l| l.len() * 4).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::clusters;

    #[test]
    fn ivf_probing_every_cell_is_exact_and_pays_for_the_centroid_scan() {
        let mut rng = Rng::new(11);
        let data = clusters(500, 8, 5, 2.0, 1.0, &mut rng);
        let ivf = IvfLite::build(&data, 16, 4, &mut rng);
        assert_eq!(ivf.efforts().last(), Some(&16));
        let q = clusters(5, 8, 5, 2.0, 1.0, &mut rng);
        for i in 0..q.n {
            let (hits, cost) = ivf.search(&data, q.row(i), 10, 16);
            assert_eq!(hits, Brute.search(&data, q.row(i), 10, 0).0);
            assert_eq!(cost, 16 + 500);
        }
    }
}
