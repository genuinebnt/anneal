//! How data is laid out in memory, and how it is read without being copied.
//!
//! [`layout`] asserts what the compiler does with `repr`, packing and niches. [`soa`] measures the cost of storing fields
//! the query does not read. [`smallstr`] avoids the allocation for short strings. [`records`] parses text three ways, from
//! copying every field to copying none. [`cast`] reads fixed-size binary records in place, with the checks that make that
//! sound. [`utf8`] prices the validation that text requires.
//!
//! Every parser and layout has a plain reference to be tested against, and the allocation count of each is measured with
//! the counting allocator from `cb-perf-measure`, because a count is exact where a time is not.

pub mod cast;
pub mod layout;
pub mod records;
pub mod smallstr;
pub mod soa;
pub mod utf8;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 15, target_sample: Duration::from_millis(15) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}
