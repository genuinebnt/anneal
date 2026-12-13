//! Estimator 4: Fast-AGMS sketches. Signed counters per (row, bucket); the dot product of two key sketches estimates the
//! join size of the FILTERED inputs. Several edges still combine by independence.

use crate::mix;
use crate::query::{Query, passes};
use crate::schema::{Db, EDGES};
use crate::stats::Stats;

const SW: usize = 1024;
const SD: usize = 3;

struct Agms(Vec<Vec<f64>>);
impl Agms {
    fn new() -> Self {
        Agms(vec![vec![0.0; SW]; SD])
    }
    fn add(&mut self, key: i64) {
        for d in 0..SD {
            let h = mix(key as u64 ^ (d as u64 + 1).wrapping_mul(0x51_7C_C1_B7_27_22_0A_95));
            self.0[d][(h % SW as u64) as usize] += if h >> 63 == 0 { 1.0 } else { -1.0 }; // +-1 sign: cross terms cancel in expectation
        }
    }
    /// Median over rows of the bucket-wise dot product: an unbiased estimate of sum_k fa(k) * fb(k).
    fn join(&self, o: &Agms) -> f64 {
        let mut v: Vec<f64> = (0..SD)
            .map(|d| self.0[d].iter().zip(&o.0[d]).map(|(a, b)| a * b).sum())
            .collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[SD / 2]
    }
}

pub(crate) fn est_sketch(db: &Db, s: &Stats, q: &Query) -> f64 {
    let base: f64 = q.tables().iter().map(|&t| s.base(q, t)).product();
    let mut est = base;
    for e in q.edges() {
        let (ct, cc, pt, pc) = EDGES[e];
        let (mut a, mut b) = (Agms::new(), Agms::new());
        let (mut na, mut nb) = (0.0, 0.0);
        (0..db.rows(ct))
            .filter(|&r| passes(db, q, ct, r))
            .for_each(|r| {
                a.add(db.t[ct][cc][r]);
                na += 1.0
            });
        (0..db.rows(pt))
            .filter(|&r| passes(db, q, pt, r))
            .for_each(|r| {
                b.add(db.t[pt][pc][r]);
                nb += 1.0
            });
        if na == 0.0 || nb == 0.0 {
            return 0.0;
        }
        est *= a.join(&b).max(0.0) / (na * nb); // join selectivity of the FILTERED endpoints
    }
    est
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_product_of_two_sketches_estimates_the_join_size() {
        let (mut a, mut b) = (Agms::new(), Agms::new());
        (0..2000).for_each(|k| a.add(k)); // keys 0..2000 once each
        (1000..3000).for_each(|k| b.add(k)); // overlap: 1000 keys
        let est = a.join(&b);
        assert!((est - 1000.0).abs() < 300.0, "{est}");
    }

    #[test]
    fn a_skewed_key_dominates_the_estimate() {
        let (mut a, mut b) = (Agms::new(), Agms::new());
        (0..500).for_each(|_| a.add(7));
        (0..40).for_each(|_| b.add(7));
        (0..1000).for_each(|k| b.add(100 + k));
        let est = a.join(&b);
        assert!(
            (est - 20_000.0).abs() < 2000.0,
            "500 x 40 matches on key 7, got {est}"
        );
    }
}
