//! A tiny product quantiser: k-means++ codebooks per block, encode and decode, eigenvalue allocation (which principal
//! component goes to which block), and `eval_pq`, which measures distortion and recall of one setup.

use crate::Rng;
use crate::linalg::{Vecs, dist2, recall, sub, topk};
use crate::pca::mean_of;

struct Pq {
    block: usize,
    /// books[block][code] = centroid
    books: Vec<Vecs>,
}

impl Pq {
    fn train(xs: &[Vec<f64>], m: usize, ksub: usize, iters: usize, rng: &mut Rng) -> Pq {
        let d = xs[0].len();
        assert_eq!(d % m, 0);
        let block = d / m;
        let books = (0..m)
            .map(|b| {
                let part: Vecs = xs
                    .iter()
                    .map(|x| x[b * block..(b + 1) * block].to_vec())
                    .collect();
                kmeans(&part, ksub, iters, rng)
            })
            .collect();
        Pq { block, books }
    }
    fn encode(&self, x: &[f64]) -> Vec<usize> {
        x.chunks(self.block)
            .zip(&self.books)
            .map(|(c, book)| nearest(c, book))
            .collect()
    }
    fn decode(&self, code: &[usize]) -> Vec<f64> {
        code.iter()
            .zip(&self.books)
            .flat_map(|(&c, b)| b[c].clone())
            .collect()
    }
}
fn nearest(x: &[f64], cents: &[Vec<f64>]) -> usize {
    (0..cents.len())
        .min_by(|&a, &b| dist2(x, &cents[a]).total_cmp(&dist2(x, &cents[b])))
        .unwrap()
}

/// Lloyd with k-means++ seeding (plain random seeds make the comparison between rotations too noisy).
fn kmeans(xs: &[Vec<f64>], k: usize, iters: usize, rng: &mut Rng) -> Vecs {
    let mut cents = vec![xs[rng.below(xs.len())].clone()];
    let mut best: Vec<f64> = xs.iter().map(|x| dist2(x, &cents[0])).collect();
    while cents.len() < k {
        let total: f64 = best.iter().sum();
        let mut target = rng.unit() * total;
        let mut pick = xs.len() - 1;
        for (i, b) in best.iter().enumerate() {
            target -= b;
            if target <= 0.0 {
                pick = i;
                break;
            }
        }
        cents.push(xs[pick].clone());
        best.iter_mut()
            .zip(xs)
            .for_each(|(b, x)| *b = b.min(dist2(x, &xs[pick])));
    }
    for _ in 0..iters {
        let mut sum = vec![vec![0.0; xs[0].len()]; k];
        let mut cnt = vec![0usize; k];
        for x in xs {
            let c = nearest(x, &cents);
            cnt[c] += 1;
            sum[c].iter_mut().zip(x).for_each(|(s, v)| *s += v);
        }
        for c in 0..k {
            if cnt[c] > 0 {
                cents[c] = sum[c].iter().map(|s| s / cnt[c] as f64).collect();
            }
        }
    }
    cents
}

/// Eigenvalue allocation: returns for each output block the list of principal component indices it receives.
pub(crate) fn allocate(values: &[f64], m: usize) -> Vec<Vec<usize>> {
    let cap = values.len() / m;
    let mut blocks = vec![Vec::new(); m];
    let mut log_product = vec![0.0f64; m];
    // `values` is already descending. Logs are taken relative to the smallest eigenvalue so every term is >= 0; otherwise values
    // below 1 would make a block look "smaller" the more components it already has.
    let floor = values.last().unwrap().max(1e-12);
    for (i, &l) in values.iter().enumerate() {
        let b = (0..m)
            .filter(|&b| blocks[b].len() < cap)
            .min_by(|&a, &b| {
                log_product[a]
                    .total_cmp(&log_product[b])
                    .then(blocks[a].len().cmp(&blocks[b].len()))
            })
            .unwrap();
        blocks[b].push(i);
        log_product[b] += (l.max(floor) / floor).ln();
    }
    blocks
}

pub(crate) struct PqResult {
    pub(crate) distortion: f64,
    pub(crate) recall10: f64,
    pub(crate) recall10_at_50: f64,
    pub(crate) block_share: Vec<f64>,
}
pub(crate) fn eval_pq(
    data: &[Vec<f64>],
    queries: &[Vec<f64>],
    truth: &[Vec<usize>],
    m: usize,
    rng: &mut Rng,
) -> PqResult {
    let pq = Pq::train(data, m, 16, 10, rng);
    let recon: Vecs = data.iter().map(|x| pq.decode(&pq.encode(x))).collect();
    let distortion = data
        .iter()
        .zip(&recon)
        .map(|(a, b)| dist2(a, b))
        .sum::<f64>()
        / data.len() as f64;
    // asymmetric distance (query exact, database reconstructed) equals what ADC lookup tables would compute
    let (mut r10, mut r50) = (0.0, 0.0);
    for (q, t) in queries.iter().zip(truth) {
        let cand = topk(q, &recon, 50);
        r10 += recall(&cand[..10], t);
        r50 += recall(&cand, t);
    }
    let mean = mean_of(data);
    let centred: Vecs = data.iter().map(|x| sub(x, &mean)).collect();
    let var: Vec<f64> = (0..mean.len())
        .map(|j| centred.iter().map(|x| x[j] * x[j]).sum::<f64>() / data.len() as f64)
        .collect();
    let total: f64 = var.iter().sum();
    let block_share = var
        .chunks(mean.len() / m)
        .map(|c| c.iter().sum::<f64>() / total)
        .collect();
    let nq = queries.len() as f64;
    PqResult {
        distortion,
        recall10: r10 / nq,
        recall10_at_50: r50 / nq,
        block_share,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_deals_components_so_each_block_gets_the_same_count() {
        let values: Vec<f64> = (0..8).map(|i| 2f64.powi(7 - i)).collect();
        let blocks = allocate(&values, 2);
        // in units of ln 2 above the smallest value, the components weigh 7, 6, ..., 0; each block ends at 14
        assert_eq!(blocks, vec![vec![0, 3, 4, 7], vec![1, 2, 5, 6]]);
    }

    #[test]
    fn pq_with_one_centroid_per_point_reconstructs_exactly() {
        let mut rng = Rng::new(6);
        let xs: Vecs = (0..4)
            .map(|i| vec![i as f64, -(i as f64), 10.0 * i as f64, 1.0])
            .collect();
        let pq = Pq::train(&xs, 2, 4, 5, &mut rng);
        for x in &xs {
            assert_eq!(&pq.decode(&pq.encode(x)), x);
        }
    }
}
