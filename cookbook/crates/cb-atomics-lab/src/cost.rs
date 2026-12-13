//! What an atomic operation costs, alone and under contention.
//!
//! Alone, on one core, an operation's price is its fence: a plain load or store costs the same as an atomic `Relaxed` one, and
//! the expensive instructions are the ones that must drain the store buffer or lock a cache line. Under contention, the
//! price is the cache line moving between cores, and the ordering stops mattering: a `Relaxed` `fetch_add` and a `SeqCst`
//! one are the same instruction on x86-64.
//!
//! [`contended`] runs the same counter four ways: one shared `fetch_add`, one shared compare-and-swap loop (which also counts
//! its failed attempts), one counter per thread on its own cache line, and one counter per thread with neighbours sharing a
//! line.

use crate::{ns_per, Padded};
use std::hint::black_box;
use std::sync::atomic::{fence, AtomicU64, Ordering};
use std::time::Instant;

/// Nanoseconds per operation for one thread, 1,000 operations per measurement.
pub fn single_thread() -> Vec<(&'static str, f64)> {
    let a = AtomicU64::new(0);
    let mut plain = 0u64;
    let mut out = Vec::new();
    macro_rules! t {
        ($name:expr, $body:expr) => {
            out.push(($name, ns_per(1000.0, || {
                for i in 0..1000u64 {
                    black_box($body(black_box(i)));
                }
            })));
        };
    }
    t!("plain store (a local)", |i| plain = i);
    t!("load Relaxed", |_| a.load(Ordering::Relaxed));
    t!("load Acquire", |_| a.load(Ordering::Acquire));
    t!("load SeqCst", |_| a.load(Ordering::SeqCst));
    t!("store Relaxed", |i| a.store(i, Ordering::Relaxed));
    t!("store Release", |i| a.store(i, Ordering::Release));
    t!("store SeqCst", |i| a.store(i, Ordering::SeqCst));
    t!("fetch_add Relaxed", |_| a.fetch_add(1, Ordering::Relaxed));
    t!("fetch_add SeqCst", |_| a.fetch_add(1, Ordering::SeqCst));
    t!("swap SeqCst", |i| a.swap(i, Ordering::SeqCst));
    t!("compare_exchange (succeeds)", |i| {
        let cur = a.load(Ordering::Relaxed);
        a.compare_exchange(cur, i, Ordering::SeqCst, Ordering::Relaxed).is_ok()
    });
    t!("fence Acquire", |_| fence(Ordering::Acquire));
    t!("fence SeqCst", |_| fence(Ordering::SeqCst));
    black_box(plain);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    SharedFetchAdd,
    SharedCasLoop,
    ShardedPadded,
    ShardedAdjacent,
}

pub struct Run {
    /// Wall-clock ns per operation, per thread.
    pub ns_per_op: f64,
    /// The counter's final value, which must equal threads x ops.
    pub total: u64,
    /// Failed compare-and-swap attempts (CAS loop only).
    pub cas_failures: u64,
}

pub fn contended(kind: Counter, threads: usize, ops: u64) -> Run {
    let shared = AtomicU64::new(0);
    let failures = AtomicU64::new(0);
    let padded: Vec<Padded<AtomicU64>> = (0..threads).map(|_| Padded::default()).collect();
    let adjacent: Vec<AtomicU64> = (0..threads).map(|_| AtomicU64::new(0)).collect();
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            let (shared, failures, padded, adjacent) = (&shared, &failures, &padded, &adjacent);
            s.spawn(move || match kind {
                Counter::SharedFetchAdd => {
                    for _ in 0..ops {
                        shared.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Counter::SharedCasLoop => {
                    let mut failed = 0;
                    for _ in 0..ops {
                        let mut cur = shared.load(Ordering::Relaxed);
                        while let Err(seen) = shared.compare_exchange_weak(cur, cur + 1, Ordering::Relaxed, Ordering::Relaxed) {
                            cur = seen;
                            failed += 1;
                        }
                    }
                    failures.fetch_add(failed, Ordering::Relaxed);
                }
                Counter::ShardedPadded => {
                    for _ in 0..ops {
                        padded[t].0.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Counter::ShardedAdjacent => {
                    for _ in 0..ops {
                        adjacent[t].fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    let elapsed = t0.elapsed().as_nanos() as f64;
    let total = match kind {
        Counter::SharedFetchAdd | Counter::SharedCasLoop => shared.load(Ordering::Relaxed),
        Counter::ShardedPadded => padded.iter().map(|c| c.0.load(Ordering::Relaxed)).sum(),
        Counter::ShardedAdjacent => adjacent.iter().map(|c| c.load(Ordering::Relaxed)).sum(),
    };
    Run { ns_per_op: elapsed / ops as f64, total, cas_failures: failures.load(Ordering::Relaxed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_counts_exactly() {
        for kind in [Counter::SharedFetchAdd, Counter::SharedCasLoop, Counter::ShardedPadded, Counter::ShardedAdjacent] {
            for threads in [1, 2, 4] {
                assert_eq!(contended(kind, threads, 50_000).total, threads as u64 * 50_000, "{kind:?} x {threads}");
            }
        }
    }

    #[test]
    fn a_cas_loop_alone_never_fails() {
        assert_eq!(contended(Counter::SharedCasLoop, 1, 100_000).cas_failures, 0);
    }
}
