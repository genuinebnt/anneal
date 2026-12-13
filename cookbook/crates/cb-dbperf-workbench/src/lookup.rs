//! A key-value read path measured as a latency distribution, not a mean. Closed loop hides queueing, so the same
//! workload is also run open loop at a fixed arrival rate with the correction from `cb-perf-measure`.

use perf_measure::histogram::Histogram;
use perf_measure::rng::Rng;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// A sorted array searched by binary search: the read path of an immutable table.
pub struct SortedKv {
    pub keys: Vec<u64>,
    pub vals: Vec<u64>,
}

impl SortedKv {
    pub fn new(n: usize) -> SortedKv {
        let keys: Vec<u64> = (0..n as u64).map(|i| i * 7 + 3).collect();
        let vals = keys.iter().map(|k| k ^ 0xABCD).collect();
        SortedKv { keys, vals }
    }
    pub fn get(&self, k: u64) -> Option<u64> {
        self.keys.binary_search(&k).ok().map(|i| self.vals[i])
    }
}

/// Zipf-like skew without a table: take the minimum of `s` uniform draws, which piles probability onto small keys.
pub fn skewed_key(rng: &mut Rng, n: u64, s: u32) -> u64 {
    (0..s).map(|_| rng.below(n)).min().unwrap()
}

/// Closed loop: each lookup starts when the last ended, so a slow one delays nothing and the histogram has no queue.
pub fn closed_loop_latency(kv: &SortedKv, lookups: usize) -> Histogram {
    let mut h = Histogram::new();
    let mut rng = Rng(5);
    let n = kv.keys.len() as u64;
    for _ in 0..lookups {
        let k = kv.keys[skewed_key(&mut rng, n, 2) as usize];
        let t = Instant::now();
        black_box(kv.get(black_box(k)));
        h.record(t.elapsed().as_nanos() as u64);
    }
    h
}

/// Open loop at one arrival every `interval`, latency measured from the intended start time.
pub fn open_loop_latency(kv: &SortedKv, lookups: usize, interval: Duration) -> Histogram {
    let mut rng = Rng(5);
    let n = kv.keys.len() as u64;
    perf_measure::openloop::open_loop(lookups, interval, |_| {
        let k = kv.keys[skewed_key(&mut rng, n, 2) as usize];
        black_box(kv.get(black_box(k)));
    })
}
