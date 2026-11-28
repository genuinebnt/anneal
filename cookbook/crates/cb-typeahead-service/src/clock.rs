//! Time and latency: an injectable clock (tests drive a `ManualClock`), and a lock-free log-linear latency
//! histogram (8 sub-buckets per octave, so a quantile is within 12.5%).

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

/// Injectable time source (seconds). Tests drive a `ManualClock`; the service uses `SystemClock`.
pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

/// A clock the caller sets: tests and the demo use it, so a run is the same every time.
pub struct ManualClock(AtomicU64);

impl ManualClock {
    /// A clock reading `t`.
    pub fn new(t: u64) -> ManualClock {
        ManualClock(AtomicU64::new(t))
    }
    /// Sets the time to `t`.
    pub fn set(&self, t: u64) {
        self.0.store(t, SeqCst);
    }
    /// Moves the time on by `dt`.
    pub fn advance(&self, dt: u64) {
        self.0.fetch_add(dt, SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.0.load(SeqCst)
    }
}

/// Seconds since the clock was started: what a real service would use.
pub struct SystemClock(Instant);

impl SystemClock {
    /// A clock that reads 0 now.
    pub fn start() -> SystemClock {
        SystemClock(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        self.0.elapsed().as_secs()
    }
}

/// Log-linear latency histogram in microseconds (8 sub-buckets per octave, <= 12.5% error), lock-free `record`.
pub(crate) struct Histogram {
    buckets: Vec<AtomicU64>,
    pub(crate) count: AtomicU64,
    pub(crate) sum: AtomicU64,
    max: AtomicU64,
}

const NB: usize = 16 + 8 * 36;

impl Histogram {
    pub(crate) fn new() -> Histogram {
        Histogram {
            buckets: (0..NB).map(|_| AtomicU64::new(0)).collect(),
            count: AtomicU64::new(0),
            sum: AtomicU64::new(0),
            max: AtomicU64::new(0),
        }
    }
    fn index(v: u64) -> usize {
        if v < 16 {
            return v as usize;
        }
        let e = 63 - v.leading_zeros() as usize;
        (16 + (e - 4) * 8 + ((v >> (e - 3)) & 7) as usize).min(NB - 1)
    }
    fn upper(idx: usize) -> u64 {
        if idx < 16 {
            return idx as u64;
        }
        let k = idx - 16;
        ((8 + (k % 8) as u64 + 1) << (k / 8 + 1)) - 1
    }
    pub(crate) fn record(&self, v: u64) {
        self.buckets[Self::index(v)].fetch_add(1, SeqCst);
        self.count.fetch_add(1, SeqCst);
        self.sum.fetch_add(v, SeqCst);
        self.max.fetch_max(v, SeqCst);
    }
    pub(crate) fn quantile(&self, q: f64) -> u64 {
        let n = self.count.load(SeqCst);
        let target = ((q * n as f64).ceil() as u64).max(1);
        let mut cum = 0;
        for (i, b) in self.buckets.iter().enumerate() {
            cum += b.load(SeqCst);
            if cum >= target {
                return Self::upper(i).min(self.max.load(SeqCst));
            }
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_clock_starts_at_zero_and_never_goes_back() {
        let c = SystemClock::start();
        let first = c.now();
        assert_eq!(first, 0, "whole seconds since start");
        assert!(c.now() >= first);
    }

    #[test]
    fn a_manual_clock_moves_only_when_told() {
        let c = ManualClock::new(5);
        c.advance(3);
        assert_eq!(c.now(), 8);
        c.set(2);
        assert_eq!(c.now(), 2);
    }
}
