//! Allocators, built from the bottom up and checked against a model.
//!
//! [`bump`] is the fastest allocator there is: a pointer increment, freed all at once, with no destructors. [`typed`] adds
//! the destructors. [`sizeclass`] is a general-purpose allocator with a free list per size, and [`threaded`] gives it a
//! per-thread cache so that threads do not contend, with cross-thread frees handled by design. [`canary`] is a wrapper that
//! detects overruns and poisons freed memory. [`model`] is the shared test: a model of live ranges and a fuzzer that checks
//! alignment, overlap and data integrity on any `GlobalAlloc`. [`fragment`] measures the memory an allocator holds that the
//! program cannot use, and [`dropglue`] covers what runs when a value goes away.
//!
//! Every allocator here is `unsafe` inside, and every `unsafe` block has a `SAFETY` comment. The tests are the argument
//! that those comments are right: the fuzzer runs hundreds of thousands of operations and fails on the first block that
//! overlaps, is misaligned, or comes back changed.

pub mod bump;
pub mod canary;
pub mod dropglue;
pub mod fragment;
pub mod model;
pub mod sizeclass;
pub mod threaded;
pub mod typed;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 15, target_sample: Duration::from_millis(15) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
