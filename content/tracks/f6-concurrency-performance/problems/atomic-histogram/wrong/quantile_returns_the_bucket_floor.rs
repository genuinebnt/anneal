use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Buckets: values below 64 each have their own; above that, 32 buckets per power of two. A value is at most
/// 1/32 below the top of its bucket.
pub const BUCKETS: usize = 64 + 58 * 32;

/// The bucket a value falls in.
pub fn bucket_of(v: u64) -> usize {
    if v < 64 {
        v as usize
    } else {
        let e = 63 - v.leading_zeros() as usize;
        let sub = (v >> (e - 5)) as usize - 32;
        64 + (e - 6) * 32 + sub
    }
}

/// The largest value that falls in bucket `idx`.
pub fn upper_bound(idx: usize) -> u64 {
    if idx < 64 {
        idx as u64
    } else {
        let k = idx - 64;
        let (e, sub) = (k / 32 + 6, (k % 32) as u64);
        ((32 + sub) << (e - 5)) + (1u64 << (e - 5)) - 1
    }
}

/// A latency histogram that many threads record into and one thread reads from time to time.
pub struct Histogram {
    counts: Vec<AtomicU64>,
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram {
            counts: (0..BUCKETS).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    /// Counts one value.
    pub fn record(&self, v: u64) {
        self.counts[bucket_of(v)].fetch_add(1, Relaxed);
    }

    /// How many values have been recorded.
    pub fn count(&self) -> u64 {
        self.counts.iter().map(|c| c.load(Relaxed)).sum()
    }

    /// The upper bound of the bucket holding the value of rank `ceil(q * count)` (at least 1) when the values are
    /// sorted. `q` is clamped to 0..=1. An empty histogram returns 0.
    pub fn quantile(&self, q: f64) -> u64 {
        let total = self.count();
        if total == 0 {
            return 0;
        }
        let rank = ((q.clamp(0.0, 1.0) * total as f64).ceil() as u64).max(1);
        let mut seen = 0;
        for (i, c) in self.counts.iter().enumerate() {
            seen += c.load(Relaxed);
            if seen >= rank {
                return if i < 64 {
                    i as u64
                } else {
                    upper_bound(i - 1) + 1
                };
            }
        }
        upper_bound(BUCKETS - 1)
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}
