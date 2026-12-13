//! What one atomic add costs, because a pin is one (and an unpin another). On x86-64 `fetch_add` is `lock xadd`. On
//! AArch64 it is either the single LSE instruction `ldadd` (every Apple chip, and what Rust emits for Apple targets) or,
//! without LSE, a load-exclusive / store-exclusive loop that retries when another core takes the line in between.

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Add {
    /// `AtomicU64::fetch_add`: whatever the target's one instruction is.
    FetchAdd,
    /// A `compare_exchange_weak` loop.
    CasLoop,
    /// `ldxr` / `stxr` written out: AArch64 without LSE.
    LlSc,
    /// A load then a store: not atomic (updates are lost under sharing), the price of the line alone.
    LoadStore,
}

impl Add {
    pub fn all() -> Vec<Add> {
        let mut v = vec![Add::FetchAdd, Add::CasLoop];
        if cfg!(target_arch = "aarch64") {
            v.push(Add::LlSc);
        }
        v.push(Add::LoadStore);
        v
    }

    pub fn name(self) -> &'static str {
        match self {
            Add::FetchAdd if cfg!(all(target_arch = "aarch64", target_vendor = "apple")) => "fetch_add (ldadd)",
            Add::FetchAdd => "fetch_add",
            Add::CasLoop => "compare-exchange loop",
            Add::LlSc => "ldxr/stxr loop",
            Add::LoadStore => "load + store (not atomic)",
        }
    }
}

#[inline(always)]
fn ll_sc(a: &AtomicU64) {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: `a.as_ptr()` is a valid, aligned u64 that other threads change only atomically. The loop stores only when the
    // exclusive monitor saw no other write since the load, so it is an atomic add.
    unsafe {
        std::arch::asm!(
            "2:",
            "ldxr {v}, [{p}]",
            "add {v}, {v}, #1",
            "stxr {s:w}, {v}, [{p}]",
            "cbnz {s:w}, 2b",
            p = in(reg) a.as_ptr(), v = out(reg) _, s = out(reg) _, options(nostack),
        );
    }
    #[cfg(not(target_arch = "aarch64"))]
    let _ = a.fetch_add(1, Relaxed);
}

#[repr(align(128))]
#[derive(Default)]
struct Line(AtomicU64);

/// Runs `ops` adds on each of `threads` threads, all on one counter (`shared`) or each on its own line. Returns the
/// nanoseconds one thread spent per add and the total the counters reached.
pub fn run(kind: Add, threads: usize, shared: bool, ops: u64) -> (f64, u64) {
    let lines: Vec<Line> = (0..if shared { 1 } else { threads }).map(|_| Line::default()).collect();
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            let a = &lines[t % lines.len()].0;
            s.spawn(move || {
                macro_rules! drive {
                    ($body:expr) => {
                        for _ in 0..ops {
                            $body;
                        }
                    };
                }
                match kind {
                    Add::FetchAdd => drive!(a.fetch_add(1, Relaxed)),
                    Add::CasLoop => drive!({
                        let mut v = a.load(Relaxed);
                        while let Err(now) = a.compare_exchange_weak(v, v + 1, Relaxed, Relaxed) {
                            v = now;
                        }
                    }),
                    Add::LlSc => drive!(ll_sc(a)),
                    Add::LoadStore => drive!(a.store(a.load(Relaxed) + 1, Relaxed)),
                }
            });
        }
    });
    let ns = start.elapsed().as_nanos() as f64 / ops as f64;
    (ns, lines.iter().map(|l| l.0.load(Relaxed)).sum())
}
