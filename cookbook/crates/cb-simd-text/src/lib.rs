//! SIMD on text.
//!
//! [`utf8`] validates UTF-8 sixteen bytes at a time with three table lookups and no branches per byte (the Keiser and Lemire
//! method), next to a byte-by-byte state machine and `std`. [`search`] finds a substring by comparing its first and last byte
//! across a whole vector at once, next to a naive scan, a rare-byte search and `std`. [`portable`] holds plain loops written
//! so the compiler can vectorise them, which is what the `target-cpu` table in the lesson compiles under different flags.
//!
//! The x86-64 versions use SSSE3 (validator) and SSE2 or AVX2 (search) and run only after a runtime feature check. The
//! AArch64 validator uses NEON, which every AArch64 CPU has; it was checked to compile but not run, because the environment
//! that wrote this crate is x86-64.

pub mod portable;
pub mod search;
pub mod utf8;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 11, target_sample: Duration::from_millis(20) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}

/// A small seeded generator (xorshift64*), so every test and table is repeatable.
pub struct Rng(pub u64);
#[allow(clippy::should_implement_trait)]
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
