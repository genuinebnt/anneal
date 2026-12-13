//! `unsafe` and the code it changes.
//!
//! [`unchecked`] takes five classic unsafe tweaks and measures what each buys against the safe form, with the same answer from
//! both. The honest result is often "nothing", and the lesson says which and why. [`niches`] shows which types cost nothing in an
//! `Option`, how a `NonZero` handle halves a table, and what `Pin` is for. [`erasure`] writes type erasure by hand, a data pointer
//! and a table of functions, and compares it with `dyn`, an enum and generics. [`noalias`] shows the code the compiler writes
//! when `&mut` lets it assume two pointers do not overlap, and the code it must write when raw pointers do not.
//!
//! Every `unsafe` block has a `SAFETY` comment. No Miri was available in the environment that wrote this crate (it needs a
//! nightly toolchain); the `unsound` feature holds examples for running there.

pub mod erasure;
pub mod niches;
pub mod noalias;
pub mod unchecked;
#[cfg(feature = "unsound")]
pub mod unsound;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 11, target_sample: Duration::from_millis(20) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
