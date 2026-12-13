//! Atomics, measured and built.
//!
//! [`litmus`] runs the two classic memory-ordering tests, store buffering and message passing, and counts the outcomes the
//! memory model forbids or allows. [`cost`] times each atomic operation and ordering alone, then under contention, and
//! [`futex`] builds a mutex and a condition variable on the Linux futex call and counts the system calls. [`tagged`] is a
//! lock-free stack that survives the ABA problem because its head carries a tag, with a scripted interleaving that breaks the
//! untagged version. [`seqlock`] is a reader-friendly lock for small values, and [`spsc`] a single-producer single-consumer
//! ring in three layouts.
//!
//! Every concurrent structure is checked by an oracle (a sum, a sequence, a count of blocks) rather than by "it did not
//! crash". The assembly behind each ordering on x86-64 and AArch64 is in `asm/orderings.rs`.

pub mod cost;
pub mod futex;
pub mod litmus;
pub mod seqlock;
pub mod spsc;
pub mod tagged;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 15, target_sample: Duration::from_millis(15) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}

/// An atomic or other value alone on a cache line, so that neighbours do not share it.
#[repr(align(64))]
#[derive(Default)]
pub struct Padded<T>(pub T);
