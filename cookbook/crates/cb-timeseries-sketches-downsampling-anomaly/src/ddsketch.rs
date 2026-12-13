//! DDSketch: a quantile sketch with a RELATIVE error guarantee.
//!
//! Values go to log-spaced buckets with ratio gamma = (1 + alpha) / (1 - alpha). A bucket answers a value within
//! relative error alpha of everything in it, so every quantile is within alpha. Two sketches merge by adding bucket
//! counts, which is exact. A bucket cap collapses the lowest buckets first.

use std::collections::BTreeMap;

/// A DDSketch with relative accuracy `alpha` and at most `max_buckets` buckets (`usize::MAX` for no cap).
#[derive(Clone)]
pub struct DdSketch {
    alpha: f64,
    gamma: f64,
    ln_gamma: f64,
    pub(crate) pos: BTreeMap<i32, u64>,
    pub(crate) neg: BTreeMap<i32, u64>,
    pub(crate) zeros: u64,
    count: u64,
    max_buckets: usize,
    pub(crate) collapsed: bool,
}
impl DdSketch {
    pub fn new(alpha: f64, max_buckets: usize) -> Self {
        let gamma = (1.0 + alpha) / (1.0 - alpha);
        DdSketch {
            alpha,
            gamma,
            ln_gamma: gamma.ln(),
            pos: BTreeMap::new(),
            neg: BTreeMap::new(),
            zeros: 0,
            count: 0,
            max_buckets,
            collapsed: false,
        }
    }
    pub(crate) fn index(&self, x: f64) -> i32 {
        (x.ln() / self.ln_gamma).ceil() as i32
    }
    fn value(&self, i: i32) -> f64 {
        2.0 * self.gamma.powi(i) / (self.gamma + 1.0)
    }
    pub fn add(&mut self, x: f64) {
        assert!(x.is_finite());
        self.count += 1;
        if x == 0.0 {
            self.zeros += 1;
        } else if x > 0.0 {
            *self.pos.entry(self.index(x)).or_default() += 1;
        } else {
            *self.neg.entry(self.index(-x)).or_default() += 1;
        }
        self.enforce_cap();
    }
    fn enforce_cap(&mut self) {
        while self.pos.len() + self.neg.len() > self.max_buckets {
            // collapse the smallest-magnitude positive bucket into its neighbour (accuracy is sacrificed for the LOWEST quantiles)
            let store = if self.pos.len() >= 2 {
                &mut self.pos
            } else {
                &mut self.neg
            };
            let (&lo, &c) = store.iter().next().unwrap();
            store.remove(&lo);
            let (&next, _) = store.iter().next().expect("cap too small");
            *store.get_mut(&next).unwrap() += c;
            self.collapsed = true;
        }
    }
    pub fn merge(&mut self, other: &DdSketch) {
        assert_eq!(
            self.alpha, other.alpha,
            "sketches must share the mapping to merge"
        );
        for (&i, &c) in &other.pos {
            *self.pos.entry(i).or_default() += c;
        }
        for (&i, &c) in &other.neg {
            *self.neg.entry(i).or_default() += c;
        }
        self.zeros += other.zeros;
        self.count += other.count;
        self.collapsed |= other.collapsed;
        self.enforce_cap();
    }
    pub(crate) fn buckets(&self) -> usize {
        self.pos.len() + self.neg.len()
    }
    /// Estimate of the element with 0-based rank floor(q (n-1)).
    pub fn quantile(&self, q: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        let rank = (q * (self.count - 1) as f64).floor() as u64;
        let mut seen = 0;
        for (&i, &c) in self.neg.iter().rev() {
            seen += c;
            if seen > rank {
                return Some(-self.value(i));
            }
        }
        seen += self.zeros;
        if seen > rank {
            return Some(0.0);
        }
        for (&i, &c) in &self.pos {
            seen += c;
            if seen > rank {
                return Some(self.value(i));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_sketch_has_no_quantile() {
        assert_eq!(DdSketch::new(0.01, usize::MAX).quantile(0.5), None);
    }

    #[test]
    fn every_quantile_is_within_alpha_of_the_value_it_stands_for() {
        let mut s = DdSketch::new(0.02, usize::MAX);
        for x in [-300.0, -2.5, 0.0, 0.001, 1.0, 7.0, 1e6] {
            s.add(x);
        }
        // seven values: quantile q answers the element of rank floor(6q)
        for (q, truth) in [
            (0.0, -300.0),
            (0.2, -2.5),
            (0.34, 0.0),
            (0.5, 0.001),
            (1.0, 1e6),
        ] {
            let est = s.quantile(q).unwrap();
            let rel = if truth == 0.0 {
                est.abs()
            } else {
                (est - truth).abs() / f64::abs(truth)
            };
            assert!(rel <= 0.02 * (1.0 + 1e-9), "q={q}: {est} for {truth}");
        }
    }

    #[test]
    fn merging_shards_gives_the_same_buckets_as_one_sketch() {
        let (mut one, mut a, mut b) = (
            DdSketch::new(0.01, usize::MAX),
            DdSketch::new(0.01, usize::MAX),
            DdSketch::new(0.01, usize::MAX),
        );
        for i in 1..=1000 {
            let x = (i as f64).powf(1.7) - 300.0;
            one.add(x);
            if i % 3 == 0 { a.add(x) } else { b.add(x) }
        }
        a.merge(&b);
        assert!(a.pos == one.pos && a.neg == one.neg && a.zeros == one.zeros);
        assert_eq!(a.quantile(0.9), one.quantile(0.9));
    }

    #[test]
    fn a_bucket_cap_is_never_exceeded() {
        let mut s = DdSketch::new(0.01, 20);
        (1..5000).for_each(|i| s.add(i as f64));
        assert!(s.buckets() <= 20 && s.collapsed);
    }
}
