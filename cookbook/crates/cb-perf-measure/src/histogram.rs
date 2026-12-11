//! A log-linear latency histogram (the idea behind HdrHistogram), and the correction for coordinated omission.
//!
//! Values are nanoseconds. Each power of two is split into 32 sub-buckets, so any recorded value is stored with a
//! relative error under 1/32 (3.1%) and the whole `u64` range fits in under 2,000 counters. Recording is two shifts and
//! an increment, cheap enough to do on a hot path.

const SUB_BITS: u32 = 5;
const SUB: u64 = 1 << SUB_BITS;
const BUCKETS: usize = (64 - SUB_BITS as usize + 1) * SUB as usize;

#[derive(Clone)]
pub struct Histogram {
    counts: Vec<u64>,
    total: u64,
    max: u64,
}

fn index(v: u64) -> usize {
    if v < SUB {
        return v as usize; // exact below 32
    }
    let msb = 63 - v.leading_zeros(); // position of the top bit, >= SUB_BITS
    let shift = msb - SUB_BITS;
    (((shift + 1) as u64) * SUB + ((v >> shift) - SUB)) as usize
}

/// The largest value that lands in bucket `i` (so quantiles never under-report).
fn upper_edge(i: usize) -> u64 {
    let i = i as u64;
    if i < SUB {
        return i;
    }
    let shift = i / SUB - 1;
    let sub = i % SUB + SUB;
    // The top bucket's edge is 2^64 - 1; compute in u128 so the shift cannot overflow.
    ((((sub + 1) as u128) << shift) - 1).min(u64::MAX as u128) as u64
}

impl Default for Histogram {
    fn default() -> Self {
        Histogram { counts: vec![0; BUCKETS], total: 0, max: 0 }
    }
}

impl Histogram {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, ns: u64) {
        self.record_n(ns, 1);
    }

    pub fn record_n(&mut self, ns: u64, n: u64) {
        self.counts[index(ns)] += n;
        self.total += n;
        self.max = self.max.max(ns);
    }

    /// Records `ns` and, if it is longer than the interval at which requests were *meant* to be sent, also the
    /// samples that the stalled sender never took: `ns - interval`, `ns - 2*interval`, and so on. This is Gil Tene's
    /// correction for **coordinated omission**: a closed-loop generator waits for a slow response before sending the
    /// next request, so it silently omits exactly the requests that would have seen the stall.
    pub fn record_corrected(&mut self, ns: u64, expected_interval: u64) {
        self.record(ns);
        if expected_interval == 0 {
            return;
        }
        let mut missing = ns.saturating_sub(expected_interval);
        while missing >= expected_interval {
            self.record(missing);
            missing -= expected_interval;
        }
    }

    pub fn len(&self) -> u64 {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub fn max(&self) -> u64 {
        self.max
    }

    /// The smallest recorded-bucket upper edge that covers at least a fraction `q` of the samples.
    pub fn quantile(&self, q: f64) -> u64 {
        assert!(self.total > 0 && (0.0..=1.0).contains(&q));
        let need = ((q * self.total as f64).ceil() as u64).max(1);
        let mut seen = 0;
        for (i, &c) in self.counts.iter().enumerate() {
            seen += c;
            if seen >= need {
                return upper_edge(i).min(self.max);
            }
        }
        self.max
    }

    pub fn merge(&mut self, other: &Histogram) {
        for (a, b) in self.counts.iter_mut().zip(&other.counts) {
            *a += b;
        }
        self.total += other.total;
        self.max = self.max.max(other.max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    #[test]
    fn index_and_edge_are_consistent_and_bounded() {
        let mut rng = Rng(5);
        for _ in 0..100_000 {
            let v = rng.next_u64() >> rng.below(64);
            let i = index(v);
            assert!(i < BUCKETS, "{v}");
            let edge = upper_edge(i);
            assert!(edge >= v, "edge {edge} below value {v}");
            if v >= SUB {
                assert!((edge - v) as f64 / v as f64 <= 1.0 / SUB as f64 + 1e-12, "{v} {edge}");
            } else {
                assert_eq!(edge, v);
            }
        }
        assert!(index(u64::MAX) < BUCKETS);
        // Buckets are monotone: a larger value never lands in an earlier bucket.
        let mut last = 0;
        for v in (0..5000).chain((13..63).map(|b| 1u64 << b)) {
            assert!(index(v) >= last, "value {v} landed before an earlier bucket");
            last = index(v);
        }
    }

    #[test]
    fn quantiles_match_an_exact_sort_within_the_error_bound() {
        let mut rng = Rng(6);
        let mut h = Histogram::new();
        let mut all: Vec<u64> = (0..50_000).map(|_| 1 + rng.below(1_000_000)).collect();
        for &v in &all {
            h.record(v);
        }
        all.sort();
        for q in [0.0, 0.1, 0.5, 0.9, 0.99, 0.999, 1.0] {
            let exact = all[((q * all.len() as f64).ceil() as usize).max(1) - 1];
            let got = h.quantile(q);
            assert!(got >= exact && (got - exact) as f64 <= exact as f64 / 31.0 + 1.0, "q {q}: got {got} exact {exact}");
        }
        assert_eq!(h.len(), 50_000);
        assert_eq!(h.max(), *all.last().unwrap());
    }

    #[test]
    fn corrected_recording_back_fills_a_stall() {
        // A 1 ms interval and one 10 ms response: nine more samples (9, 8, ... 1 ms) were never sent.
        let mut h = Histogram::new();
        h.record_corrected(10_000_000, 1_000_000);
        assert_eq!(h.len(), 10);
        let mut plain = Histogram::new();
        plain.record(10_000_000);
        assert_eq!(plain.len(), 1);
        assert!(h.quantile(0.5) <= 6_000_000 && h.quantile(0.5) >= 4_900_000, "{}", h.quantile(0.5));
        // Responses shorter than the interval are recorded once.
        let mut s = Histogram::new();
        s.record_corrected(900_000, 1_000_000);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn merge_adds_counts() {
        let (mut a, mut b) = (Histogram::new(), Histogram::new());
        a.record_n(100, 3);
        b.record_n(1_000_000, 1);
        a.merge(&b);
        assert_eq!(a.len(), 4);
        assert!((100..=103).contains(&a.quantile(0.5)), "{}", a.quantile(0.5)); // bucket upper edge, within 3%
        assert!(a.quantile(1.0) >= 1_000_000 - 1);
    }
}
