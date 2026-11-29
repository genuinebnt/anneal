//! Bloom filters, one per run, and Monkey: the same memory spent so that small, shallow runs get more bits per key
//! than the big, deep ones.

use crate::{LN2, mix};

/// A bloom filter over one run's keys, with double hashing: no false negatives, a tunable false-positive rate.
#[derive(Clone)]
pub struct Bloom {
    bits: Vec<u64>,
    pub(crate) m: usize,
    pub(crate) k: u32,
}
impl Bloom {
    pub(crate) fn build(keys: &[u64], bpk: f64) -> Option<Bloom> {
        if bpk <= 0.05 || keys.is_empty() {
            return None;
        }
        let m = ((keys.len() as f64 * bpk).ceil() as usize).max(64);
        let k = ((bpk * LN2).round() as u32).max(1);
        let mut b = Bloom {
            bits: vec![0; m.div_ceil(64)],
            m,
            k,
        };
        for &key in keys {
            let (h1, h2) = Bloom::hashes(key);
            for i in 0..k as u64 {
                let bit = (h1.wrapping_add(i.wrapping_mul(h2)) % m as u64) as usize;
                b.bits[bit / 64] |= 1 << (bit % 64);
            }
        }
        Some(b)
    }
    fn hashes(key: u64) -> (u64, u64) {
        let h = mix(key ^ 0x5bd1_e995);
        (h, mix(h) | 1)
    }
    pub(crate) fn maybe(&self, key: u64) -> bool {
        let (h1, h2) = Bloom::hashes(key);
        (0..self.k as u64).all(|i| {
            let bit = (h1.wrapping_add(i.wrapping_mul(h2)) % self.m as u64) as usize;
            self.bits[bit / 64] >> (bit % 64) & 1 == 1
        })
    }
}

/// Monkey: minimise the sum of false-positive rates p_i for a fixed memory budget (bits). Optimal Bloom filters need
/// n_i*ln(1/p_i)/ln2^2 bits; the Lagrangian gives p_i = min(1, lambda*n_i). Bisect lambda until the budget is spent.
pub fn monkey_bits_per_key(sizes: &[usize], budget_bits: f64) -> Vec<f64> {
    let spent = |lambda: f64| -> f64 {
        sizes
            .iter()
            .map(|&n| {
                let p = (lambda * n as f64).min(1.0);
                n as f64 * (1.0 / p).ln() / (LN2 * LN2)
            })
            .sum()
    };
    let (mut lo, mut hi) = (1e-15f64, 1.0f64);
    for _ in 0..200 {
        let mid = (lo * hi).sqrt();
        if spent(mid) > budget_bits {
            lo = mid
        } else {
            hi = mid
        }
    }
    sizes
        .iter()
        .map(|&n| {
            let p = (hi * n as f64).min(1.0);
            (1.0 / p).ln() / (LN2 * LN2)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_never_forgets_a_key_it_was_built_with() {
        let keys: Vec<u64> = (0..1000).map(|i| i * 2).collect();
        let b = Bloom::build(&keys, 8.0).unwrap();
        assert!(keys.iter().all(|&k| b.maybe(k)));
    }

    #[test]
    fn no_filter_for_an_empty_run_or_a_tiny_budget() {
        assert!(Bloom::build(&[], 10.0).is_none());
        assert!(
            Bloom::build(&[1, 2, 3], 0.05).is_none(),
            "0.05 bits per key is no filter at all"
        );
    }

    #[test]
    fn monkey_with_equal_runs_is_the_uniform_allocation() {
        let bpk = monkey_bits_per_key(&[1000, 1000, 1000], 5.0 * 3000.0);
        assert!(bpk.iter().all(|b| (b - 5.0).abs() < 1e-6), "{bpk:?}");
    }
}
