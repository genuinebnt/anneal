//! The instruments: a counter, a gauge (an f64 in an `AtomicU64`), a fixed-bucket histogram with PromQL's quantile
//! rule, and a log-bucketed sketch whose answer is within a relative error of the true quantile value. The
//! histogram only promises the right bucket; the sketch promises the value, and two sketches merge.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::*};

/// A counter: only goes up, and a restart sets it back to 0.
#[derive(Default)]
pub struct Counter(AtomicU64);
impl Counter {
    pub fn add(&self, n: u64) {
        self.0.fetch_add(n, Relaxed); // a statistic: no other data is published through it
    }
    pub fn get(&self) -> u64 {
        self.0.load(Relaxed)
    }
}

/// f64 in an AtomicU64. `add` is a CAS loop because there is no atomic float add.
#[derive(Default)]
pub struct Gauge(AtomicU64);
impl Gauge {
    pub fn set(&self, v: f64) {
        self.0.store(v.to_bits(), Relaxed);
    }
    pub fn add(&self, d: f64) {
        let _ = self.0.fetch_update(Relaxed, Relaxed, |bits| {
            Some((f64::from_bits(bits) + d).to_bits())
        });
    }
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Relaxed))
    }
}

/// A fixed-bucket histogram: one counter per bucket, plus the sum of what it observed.
pub struct Histogram {
    pub(crate) bounds: Vec<f64>, // strictly increasing upper bounds, without +Inf
    buckets: Vec<AtomicU64>,     // NOT cumulative in memory; one extra for +Inf
    pub(crate) sum: Gauge,
}

impl Histogram {
    pub fn new(bounds: Vec<f64>) -> Self {
        assert!(bounds.windows(2).all(|w| w[0] < w[1]) && bounds.iter().all(|b| b.is_finite()));
        let buckets = (0..=bounds.len()).map(|_| AtomicU64::new(0)).collect();
        Histogram {
            bounds,
            buckets,
            sum: Gauge::default(),
        }
    }
    pub fn linear(start: f64, width: f64, n: usize) -> Self {
        Self::new((0..n).map(|i| start + width * i as f64).collect())
    }
    pub fn exponential(start: f64, factor: f64, n: usize) -> Self {
        Self::new((0..n).map(|i| start * factor.powi(i as i32)).collect())
    }
    pub fn observe(&self, v: f64) {
        if v.is_nan() {
            return; // NaN compares as neither side of a bound, and one NaN would poison the sum
        }
        let i = self.bounds.partition_point(|&b| b < v); // first bound >= v: `le` is inclusive
        self.buckets[i].fetch_add(1, Relaxed);
        self.sum.add(v);
    }
    pub fn cumulative(&self) -> Vec<u64> {
        self.buckets
            .iter()
            .scan(0, |acc, b| {
                *acc += b.load(Relaxed);
                Some(*acc)
            })
            .collect()
    }
    /// PromQL's `histogram_quantile` rule for classic buckets: rank = q * count, then interpolate linearly in that bucket.
    /// It differs at the edges: no data or a NaN `q` gives `None`, other `q` is clamped to 0..=1, and empty buckets are skipped.
    pub fn quantile(&self, q: f64) -> Option<f64> {
        let cum = self.cumulative();
        let total = *cum.last()?;
        if total == 0 || q.is_nan() {
            return None;
        }
        let rank = q.clamp(0.0, 1.0) * total as f64; // not rounded up
        let i = cum.partition_point(|&c| c == 0 || (c as f64) < rank);
        if i == self.bounds.len() {
            return self.bounds.last().copied(); // the answer is somewhere above the last bound: all we can say
        }
        if i == 0 && self.bounds[0] <= 0.0 {
            return Some(self.bounds[0]); // nothing says how low the first bucket reaches
        }
        let (low, below) = if i == 0 {
            (0.0, 0)
        } else {
            (self.bounds[i - 1], cum[i - 1])
        };
        Some(low + (self.bounds[i] - low) * (rank - below as f64) / (cum[i] - below) as f64)
    }
}

/// Mergeable quantile sketch with a relative-error guarantee, for positive values.
#[derive(Clone)]
pub struct Sketch {
    gamma: f64,
    buckets: BTreeMap<i32, u64>,
    pub(crate) count: u64,
}

impl Sketch {
    pub fn new(alpha: f64) -> Self {
        assert!(
            alpha > 0.0 && alpha < 1.0,
            "relative error must be between 0 and 1"
        );
        Sketch {
            gamma: (1.0 + alpha) / (1.0 - alpha),
            buckets: BTreeMap::new(),
            count: 0,
        }
    }
    pub fn record_n(&mut self, v: f64, n: u64) {
        assert!(v > 0.0 && v.is_finite());
        *self
            .buckets
            .entry((v.ln() / self.gamma.ln()).ceil() as i32)
            .or_default() += n;
        self.count += n;
    }
    pub fn record(&mut self, v: f64) {
        self.record_n(v, 1);
    }
    /// HdrHistogram's `recordValueWithExpectedInterval`.
    pub fn record_corrected(&mut self, v: f64, expected_interval: f64) {
        self.record(v);
        if expected_interval <= 0.0 {
            return;
        }
        let mut missing = v - expected_interval;
        while missing >= expected_interval {
            self.record(missing);
            missing -= expected_interval;
        }
    }
    pub fn merge(&mut self, other: &Sketch) {
        assert_eq!(
            self.gamma, other.gamma,
            "only sketches with the same buckets merge exactly"
        );
        other
            .buckets
            .iter()
            .for_each(|(&k, &n)| *self.buckets.entry(k).or_default() += n);
        self.count += other.count;
    }
    /// The value of rank ceil(q n) (nearest-rank definition).
    pub fn quantile(&self, q: f64) -> Option<f64> {
        let rank = ((q * self.count as f64).ceil() as u64).clamp(1, self.count.max(1));
        let mut seen = 0;
        for (&i, &n) in &self.buckets {
            seen += n;
            if seen >= rank {
                return Some(2.0 * self.gamma.powi(i) / (self.gamma + 1.0));
            }
        }
        None
    }
}
pub(crate) fn exact_quantile(sorted: &[f64], q: f64) -> f64 {
    sorted[((q * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_is_inclusive_and_values_above_the_last_bound_land_in_inf() {
        let h = Histogram::new(vec![1.0, 2.0]);
        [1.0, 2.0, 2.0001].into_iter().for_each(|v| h.observe(v));
        assert_eq!(h.cumulative(), [1, 2, 3]);
    }

    #[test]
    fn the_sketch_needs_fewer_buckets_than_values() {
        let mut s = Sketch::new(0.02);
        (1..=10_000).for_each(|v| s.record(f64::from(v)));
        assert_eq!(s.count, 10_000);
        assert!(s.buckets.len() < 250, "log-sized: {}", s.buckets.len());
    }

    #[test]
    fn back_filling_adds_the_missing_samples_of_one_slow_reply() {
        let mut s = Sketch::new(0.01);
        s.record_corrected(50.0, 10.0);
        assert_eq!(s.count, 5, "50 plus 40, 30, 20 and 10");
    }
}
