//! A log-linear latency histogram: 8 sub-buckets per power of two, so at most 12.5% relative error, with a lock-free
//! `record`. The Prometheus `le` bounds fall inside these approximate buckets, so each bound also has an exact counter.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;

/// Log-linear histogram (8 sub-buckets per power of two, so <= 12.5% relative error), lock-free `record`.
/// Values are microseconds and may be any `u64`. Same idea as HdrHistogram, in a page of code.
/// The `le` bounds of the Prometheus report fall inside these approximate buckets, so each bound also has an exact counter.
pub struct Histogram {
    buckets: Vec<AtomicU64>,
    /// `exact[i]` counts samples in `(LE_US[i - 1], LE_US[i]]`; larger samples appear only in `count`.
    exact: [AtomicU64; LE_US.len()],
    count: AtomicU64,
    pub(crate) sum: AtomicU64,
    max: AtomicU64,
}

const NB: usize = 16 + 8 * 60; // 16 exact values, then 8 buckets for each of 2^4 ..= 2^63: all of u64

/// Upper bounds (inclusive, microseconds) of the buckets in the Prometheus report.
pub(crate) const LE_US: [u64; 9] = [100, 250, 500, 1000, 2500, 5000, 10_000, 50_000, 100_000];

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram {
            buckets: (0..NB).map(|_| AtomicU64::new(0)).collect(),
            exact: Default::default(),
            count: AtomicU64::new(0),
            sum: AtomicU64::new(0),
            max: AtomicU64::new(0),
        }
    }
    pub(crate) fn index(v: u64) -> usize {
        if v < 16 {
            return v as usize;
        }
        let e = 63 - v.leading_zeros() as usize; // floor(log2 v) >= 4
        let sub = ((v >> (e - 3)) & 7) as usize; // the 3 bits after the leading one
        16 + (e - 4) * 8 + sub
    }
    /// Largest value that maps to bucket `idx`.
    pub(crate) fn upper(idx: usize) -> u64 {
        if idx < 16 {
            return idx as u64;
        }
        let k = idx - 16;
        let (e, sub) = (k / 8 + 4, (k % 8) as u64);
        let width = 1u64 << (e - 3);
        (8 + sub) * width + (width - 1) // in this order the last bucket ends at u64::MAX without overflow
    }
    pub fn record(&self, v: u64) {
        self.count.fetch_add(1, SeqCst); // first: `cumulative` is then never ahead of a `count` read after it
        self.buckets[Self::index(v)].fetch_add(1, SeqCst);
        if let Some(i) = LE_US.iter().position(|&le| v <= le) {
            self.exact[i].fetch_add(1, SeqCst);
        }
        let _ = self
            .sum
            .fetch_update(SeqCst, SeqCst, |s| Some(s.saturating_add(v))); // a plain add would wrap
        self.max.fetch_max(v, SeqCst);
    }
    pub fn count(&self) -> u64 {
        self.count.load(SeqCst)
    }
    /// Smallest bucket upper bound such that at least `q` of the samples are <= it (clamped to the true max).
    pub fn quantile(&self, q: f64) -> u64 {
        let n = self.count();
        if n == 0 {
            return 0;
        }
        let target = ((q * n as f64).ceil() as u64).max(1);
        let mut cum = 0;
        for (i, b) in self.buckets.iter().enumerate() {
            cum += b.load(SeqCst);
            if cum >= target {
                return Self::upper(i).min(self.max.load(SeqCst));
            }
        }
        self.max.load(SeqCst)
    }
    /// Prometheus cumulative buckets: for each bound in `LE_US`, the number of samples `<=` it.
    pub(crate) fn cumulative(&self) -> [u64; LE_US.len()] {
        let mut total = 0;
        std::array::from_fn(|i| {
            total += self.exact[i].load(SeqCst);
            total
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_histogram_answers_zero_and_a_quantile_never_passes_the_max() {
        let h = Histogram::new();
        assert_eq!((h.count(), h.quantile(0.5)), (0, 0));
        h.record(1000);
        assert_eq!(
            h.quantile(1.0),
            1000,
            "the bucket ends above 1000, but the true max is 1000"
        );
    }

    #[test]
    fn every_bucket_index_maps_back_to_a_bound_at_or_above_the_value() {
        for v in (0..5000).chain([u64::MAX / 3, u64::MAX]) {
            let i = Histogram::index(v);
            assert!(i < NB && Histogram::upper(i) >= v, "value {v}");
            assert!(
                i == 0 || Histogram::upper(i - 1) < v,
                "value {v} sits in the lowest bucket that holds it"
            );
        }
    }
}
