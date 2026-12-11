//! Input and output, where the cost is the number of times you cross into the kernel.
//!
//! A system call costs a fixed toll before it moves a byte. [`syscalls`] measures that toll, then writes and reads the same
//! data record by record, buffered, and vectored, counting the calls exactly with a wrapper and checking that every variant
//! produces the same bytes. [`copy`] moves a file with a read-and-write loop at four buffer sizes, with `sendfile`, and with
//! the standard library's `io::copy`. [`reactor`] serves many connections from one thread with `epoll`, against a thread per
//! connection, and counts how many ready sockets each `epoll_wait` returns. [`uring`] is a minimal `io_uring` written against
//! the kernel's structures: it submits a batch of operations with one call.
//!
//! Linux only. The calls are made through `extern "C"` declarations of functions the standard library already links, so the
//! crate has no dependencies. macOS (`kqueue`) and Windows (IOCP) are not covered; see the README.

#[cfg(target_os = "linux")]
pub mod copy;
#[cfg(target_os = "linux")]
pub mod reactor;
#[cfg(target_os = "linux")]
pub mod sys;
#[cfg(target_os = "linux")]
pub mod syscalls;
#[cfg(target_os = "linux")]
pub mod uring;

use perf_measure::harness::Config;
use std::time::Duration;

pub fn config() -> Config {
    Config { warmup: Duration::from_millis(100), samples: 11, target_sample: Duration::from_millis(30) }
}

/// Median ns of `f` per call, divided by `per`.
pub fn ns_per<R>(per: f64, f: impl FnMut() -> R) -> f64 {
    perf_measure::harness::bench(&config(), f).summary().median / per
}

/// A fast, order-sensitive hash for checking that two byte streams are equal (FNV-1a, 64-bit).
pub fn fnv(bytes: &[u8], mut h: u64) -> u64 {
    for &b in bytes {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

pub const FNV_START: u64 = 0xcbf29ce484222325;
