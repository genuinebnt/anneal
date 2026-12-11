//! The benchmark harness: calibrate, warm up, sample, summarize.
//!
//! What goes wrong with a naive `Instant::now(); f(); elapsed()`:
//!
//! - The clock itself costs 15 to 40 ns and ticks in steps. A function that takes 3 ns cannot be timed one call at a
//!   time. So each **sample** times a batch of `iters` calls and divides.
//! - The first calls run with cold caches, a cold branch predictor and a CPU that may still be clocking up. So
//!   **warm up** before sampling.
//! - The optimizer deletes work whose result is unused. So the result goes through `black_box`, and so does the input.
//! - One number hides everything. So collect many samples and report the median and the spread.

use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::stats::{Summary, summarize};

#[derive(Debug, Clone)]
pub struct Config {
    pub warmup: Duration,
    pub samples: usize,
    /// How long one sample (a batch of calls) should take. Long enough that clock cost is under 0.1%.
    pub target_sample: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Config { warmup: Duration::from_millis(100), samples: 30, target_sample: Duration::from_millis(5) }
    }
}

impl Config {
    /// A fast setting for tests: noisier, but quick.
    pub fn quick() -> Self {
        Config { warmup: Duration::from_millis(20), samples: 15, target_sample: Duration::from_millis(2) }
    }
}

#[derive(Debug, Clone)]
pub struct Measurement {
    pub iters_per_sample: u64,
    /// Nanoseconds per call, one entry per sample, in the order taken (the order shows drift).
    pub ns_per_iter: Vec<f64>,
}

impl Measurement {
    pub fn summary(&self) -> Summary {
        summarize(&self.ns_per_iter)
    }
}

fn run_batch<R>(f: &mut impl FnMut() -> R, iters: u64) -> Duration {
    let start = Instant::now();
    for _ in 0..iters {
        black_box(f());
    }
    start.elapsed()
}

/// Doubles the batch size until one batch takes about `target`, then scales to hit it.
pub fn calibrate<R>(f: &mut impl FnMut() -> R, target: Duration) -> u64 {
    let mut iters = 1u64;
    loop {
        let t = run_batch(f, iters);
        if t >= target / 4 || iters >= 1 << 40 {
            let scaled = (iters as f64 * target.as_secs_f64() / t.as_secs_f64().max(1e-9)).ceil() as u64;
            return scaled.max(1);
        }
        iters *= 2;
    }
}

pub fn bench<R>(cfg: &Config, mut f: impl FnMut() -> R) -> Measurement {
    let warm_end = Instant::now() + cfg.warmup;
    while Instant::now() < warm_end {
        black_box(f());
    }
    let iters = calibrate(&mut f, cfg.target_sample);
    let ns_per_iter = (0..cfg.samples).map(|_| run_batch(&mut f, iters).as_nanos() as f64 / iters as f64).collect();
    Measurement { iters_per_sample: iters, ns_per_iter }
}

/// The cost of one `Instant::now()` pair, in ns: the floor under any single-call timing.
pub fn timer_overhead_ns() -> f64 {
    const N: u32 = 100_000;
    let start = Instant::now();
    for _ in 0..N {
        black_box(Instant::now());
    }
    start.elapsed().as_nanos() as f64 / N as f64
}

/// The smallest nonzero step the clock reports, in ns.
pub fn timer_resolution_ns() -> u128 {
    let mut best = u128::MAX;
    for _ in 0..1000 {
        let a = Instant::now();
        let mut b = Instant::now();
        while b == a {
            b = Instant::now();
        }
        best = best.min((b - a).as_nanos());
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_hits_the_target_batch_time() {
        let mut work = || (0..100u64).fold(0u64, |a, b| black_box(a.wrapping_add(b * b)));
        let target = Duration::from_millis(3);
        let iters = calibrate(&mut work, target);
        let t = run_batch(&mut work, iters);
        assert!(t > target / 3 && t < target * 3, "batch took {t:?} for target {target:?}");
    }

    #[test]
    fn a_ten_times_longer_function_measures_about_ten_times_longer() {
        let cfg = Config::quick();
        let short = bench(&cfg, || (0..1_000u64).fold(0u64, |a, b| black_box(a ^ b.wrapping_mul(31)))).summary();
        let long = bench(&cfg, || (0..10_000u64).fold(0u64, |a, b| black_box(a ^ b.wrapping_mul(31)))).summary();
        let ratio = long.median / short.median;
        assert!((5.0..20.0).contains(&ratio), "ratio {ratio}");
    }

    #[test]
    fn timer_facts_are_sane() {
        let o = timer_overhead_ns();
        assert!(o > 1.0 && o < 5_000.0, "overhead {o}");
        assert!(timer_resolution_ns() >= 1);
    }

    /// Without `black_box` on the result the optimizer may remove the loop; with it the time scales with n.
    #[test]
    fn black_box_keeps_the_work() {
        let cfg = Config::quick();
        let n = black_box(50_000u64);
        let s = bench(&cfg, || (0..n).map(black_box).sum::<u64>()).summary();
        assert!(s.median > 1_000.0, "50k iterations took {} ns: removed?", s.median);
    }
}
