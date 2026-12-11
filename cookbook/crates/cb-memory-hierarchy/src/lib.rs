//! The memory hierarchy, measured from the outside.
//!
//! Each module isolates one layer between the core and the data: the caches ([`chase`], [`stride`]), the address
//! translation and the kernel ([`pages`]), the instruction side ([`icache`]), the coherence traffic between cores
//! ([`sharing`]) and, as a bridge to the branch predictor, [`sorted`]. Every experiment changes one variable and holds the
//! arithmetic fixed, so the time that moves is the memory system.
//!
//! A pointer-chase ladder is the one experiment that needs no counters. It reads the sizes of the caches off the shape of a
//! curve. A virtual machine may report different sizes from what a program can observe, and the curve is what the program
//! actually experiences.

pub mod chase;
pub mod icache;
#[cfg(unix)]
pub mod pages;
pub mod sharing;
pub mod sorted;
pub mod stride;

use perf_measure::harness::Config;
use std::time::Duration;

/// A configuration for the larger experiments: fewer, longer samples, because one sample of a 1 GiB chase takes a while.
pub fn config() -> Config {
    Config { warmup: Duration::from_millis(50), samples: 9, target_sample: Duration::from_millis(20) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
