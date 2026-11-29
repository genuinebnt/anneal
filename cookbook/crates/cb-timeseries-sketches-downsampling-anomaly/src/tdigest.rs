//! t-digest: a quantile sketch with a small RANK error, smallest in the tails.
//!
//! Centroids (mean, weight) may grow large in the middle and must stay small near q = 0 and q = 1: a cluster may span
//! at most one unit of the scale function k(q) = delta / (2 pi) asin(2q - 1). Merging concatenates the centroids and
//! compresses again.

/// A t-digest with compression `delta`: about `delta` centroids, whatever the input size.
#[derive(Clone)]
pub struct TDigest {
    delta: f64,
    pub(crate) cents: Vec<(f64, f64)>, // (mean, weight) sorted by mean
    buf: Vec<f64>,
    total: f64,
    min: f64,
    max: f64,
}
impl TDigest {
    pub fn new(delta: f64) -> Self {
        TDigest {
            delta,
            cents: vec![],
            buf: vec![],
            total: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }
    fn k(&self, q: f64) -> f64 {
        self.delta / (2.0 * std::f64::consts::PI) * (2.0 * q - 1.0).clamp(-1.0, 1.0).asin()
    }
    pub fn add(&mut self, x: f64) {
        self.buf.push(x);
        self.min = self.min.min(x);
        self.max = self.max.max(x);
        self.total += 1.0;
        if self.buf.len() >= (self.delta as usize) * 20 {
            self.compress();
        }
    }
    pub(crate) fn compress(&mut self) {
        let mut all: Vec<(f64, f64)> = std::mem::take(&mut self.cents);
        all.extend(self.buf.drain(..).map(|x| (x, 1.0)));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = vec![];
        let mut cur = all[0];
        let mut w_before = 0.0; // weight strictly before `cur`
        for &(m, w) in &all[1..] {
            let (q_left, q_right) = (w_before / self.total, (w_before + cur.1 + w) / self.total);
            if self.k(q_right) - self.k(q_left) <= 1.0 {
                cur = ((cur.0 * cur.1 + m * w) / (cur.1 + w), cur.1 + w);
            } else {
                w_before += cur.1;
                out.push(cur);
                cur = (m, w);
            }
        }
        out.push(cur);
        self.cents = out;
    }
    pub(crate) fn merge(&mut self, other: &TDigest) {
        let mut o = other.clone();
        o.compress();
        self.cents.extend(o.cents);
        self.total += o.total;
        self.min = self.min.min(o.min);
        self.max = self.max.max(o.max);
        if !self.cents.is_empty() {
            self.cents.sort_by(|a, b| a.0.total_cmp(&b.0));
            self.compress();
        }
    }
    pub fn quantile(&mut self, q: f64) -> f64 {
        if !self.buf.is_empty() || self.cents.is_empty() {
            self.compress();
        }
        let target = q * self.total;
        let c = &self.cents;
        let first_half = c[0].1 / 2.0;
        if target <= first_half {
            return self.min + (c[0].0 - self.min) * (target / first_half);
        }
        let mut cum = 0.0;
        for i in 0..c.len() {
            let center = cum + c[i].1 / 2.0;
            if i + 1 < c.len() {
                let next_center = cum + c[i].1 + c[i + 1].1 / 2.0;
                if target < next_center {
                    return c[i].0
                        + (c[i + 1].0 - c[i].0) * (target - center) / (next_center - center);
                }
            }
            cum += c[i].1;
        }
        let last_half = c[c.len() - 1].1 / 2.0;
        // upper tail (target >= last centre): interpolate from the last centroid (at its centre) to the exact max (at q = 1)
        self.max
            + (c[c.len() - 1].0 - self.max) * ((self.total - target) / last_half).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_are_the_exact_min_and_max() {
        let mut td = TDigest::new(50.0);
        (0..10_000).for_each(|i| td.add(((i * 7919) % 10_000) as f64));
        assert_eq!(td.quantile(0.0), 0.0);
        assert_eq!(td.quantile(1.0), 9999.0);
        let mid = td.quantile(0.5);
        assert!((mid - 5000.0).abs() < 50.0, "median {mid}");
    }

    #[test]
    fn compression_keeps_the_centroid_count_near_delta() {
        let mut td = TDigest::new(50.0);
        (0..100_000).for_each(|i| td.add(i as f64));
        td.compress();
        assert!(td.cents.len() < 100, "{} centroids", td.cents.len());
        let weight: f64 = td.cents.iter().map(|c| c.1).sum();
        assert_eq!(weight, 100_000.0, "no sample is lost");
    }
}
