//! Hash functions and hash tables.
//!
//! [`hashers`] holds four hash functions and the three ways to judge one: how fast it is, whether flipping an input bit flips
//! half the output bits (avalanche), and whether keys with a pattern land in different buckets. [`swiss`] is a hash table
//! built the way `hashbrown`, and so `std::collections::HashMap`, is: a byte of metadata per slot, probed sixteen at a time with
//! one instruction. [`linear`] is the plain alternative, linear probing over the keys themselves. Every table is checked against
//! `HashMap` under a random sequence of inserts, lookups and removals.

pub mod hashers;
pub mod linear;
pub mod swiss;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 11, target_sample: Duration::from_millis(20) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
