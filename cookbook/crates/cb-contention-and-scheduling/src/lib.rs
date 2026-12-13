//! Where threads wait, and what to do about it.
//!
//! [`tls`] shows what a `thread_local!` access costs and builds the standard fix for a hot shared counter: each thread counts
//! privately and flushes in batches. [`pool`] runs the same work on a pool with one shared queue and on a work-stealing pool,
//! for fine and coarse tasks, balanced and skewed. [`exec`] is a small async executor, a task that blocks it, and the two
//! repairs: yield on a budget, or move the blocking call to its own thread. [`queueing`] is an exact simulation of
//! head-of-line blocking and of what a full queue should do.
//!
//! The simulation is deterministic and its results are exact; the thread-based experiments are timings on a shared VM, and
//! their tables give ranges.

pub mod exec;
pub mod pool;
pub mod queueing;
pub mod tls;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 15, target_sample: Duration::from_millis(15) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
