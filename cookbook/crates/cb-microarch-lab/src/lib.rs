//! What the core does with a loop, measured in cycles.
//!
//! A loop's time is set by its slowest resource: a chain of dependent operations (latency), the number of operations the
//! core can start per cycle (throughput), or the memory system. Instruction counts see none of this. The experiments here
//! hold the instruction count nearly fixed and change only the dependencies, the addresses or the data, so the time that
//! moves is the microarchitecture.
//!
//! Cycles are derived, not read. This machine has no performance-monitoring unit, so [`ghz`] calibrates the clock from a
//! chain of one-cycle adds, and every table divides nanoseconds by that clock. Treat a cycle count here as good to about
//! 10%, and the shape of a table as the finding.

pub mod branches;
pub mod chains;
pub mod mca;
pub mod memory;
pub mod valgrind;

use perf_measure::harness::{bench, Config};
use std::hint::black_box;
use std::time::Duration;

/// A configuration for these experiments: short samples, enough of them for a rank test.
pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 21, target_sample: Duration::from_millis(10) }
}

/// The core clock in GHz, from a chain of dependent 64-bit multiplies. Each `imul` needs the result of the one before, and
/// an integer multiply has a latency of three cycles on every recent Intel and AMD core. 64 multiplies per call, many
/// calls, median.
///
/// A chain of `add reg, 1` looks like the natural choice and is wrong. Intel's newer cores fold immediate adds at
/// register rename and run such a chain at several adds per cycle, so the first version of this function reported 20 GHz.
/// Fixing the instruction was not enough. The calls must also depend on each other.
pub fn ghz() -> f64 {
    let cfg = config();
    // Each call starts from the previous call's result. With independent calls the core overlaps neighbouring chains in its
    // out-of-order window, and the first version of this function reported 11 GHz for that reason.
    let mut x = 3u64;
    let m = bench(&cfg, || {
        x = mul_chain(black_box(x));
        x
    });
    CHAIN_LEN as f64 * MUL_LATENCY / m.summary().median
}

/// Cycles of latency assumed for the calibration multiply.
pub const MUL_LATENCY: f64 = 3.0;

pub const CHAIN_LEN: usize = 64;

#[cfg(target_arch = "x86_64")]
#[inline(never)]
fn mul_chain(mut x: u64) -> u64 {
    // SAFETY: registers only; 64 dependent multiplies of the same register.
    unsafe {
        std::arch::asm!(
            ".rept 64",
            "imul {x}, {x}",
            ".endr",
            x = inout(reg) x,
            options(nomem, nostack)
        );
    }
    x
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
fn mul_chain(mut x: u64) -> u64 {
    // SAFETY: registers only; 64 dependent multiplies of the same register.
    unsafe {
        std::arch::asm!(
            ".rept 64",
            "mul {x}, {x}, {x}",
            ".endr",
            x = inout(reg) x,
            options(nomem, nostack)
        );
    }
    x
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
#[inline(never)]
fn mul_chain(mut x: u64) -> u64 {
    for _ in 0..CHAIN_LEN {
        x = black_box(x).wrapping_mul(1);
    }
    x
}

/// Median nanoseconds of `f` per call, divided by `per` units of work.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    bench(&config(), f).summary().median / per
}

/// Nanoseconds to cycles.
pub fn cycles(ns: f64, ghz: f64) -> f64 {
    ns * ghz
}
