//! Litmus tests: tiny programs whose outcomes show what the memory model allows.
//!
//! **Store buffering (SB).** Thread 1 stores `x = 1` and loads `y`. Thread 2 stores `y = 1` and loads `x`. If both loads
//! return 0, each thread's load ran before the other's store became visible. Only sequential consistency forbids that: with
//! `Release` stores and `Acquire` loads it is allowed, and on x86-64 it really happens, because a store waits in the store
//! buffer while the later load goes ahead. `SeqCst` stores compile to `xchg`, which drains the buffer, so the outcome stops.
//!
//! **Message passing (MP).** Thread 1 writes `data` then sets `flag`. Thread 2 reads `flag`, then `data`. Seeing the flag set
//! and the data unset is the bad outcome. `Release` on the flag store and `Acquire` on the flag load forbid it. `Relaxed`
//! allows it in the language, but x86-64 never reorders two stores or two loads, so the hardware hides the difference: the
//! test passes on x86 with `Relaxed` and can fail on AArch64. A passing run on one machine proves nothing about the rule.
//!
//! Each round uses fresh cells on separate cache lines, and the threads meet at a counter barrier before each round so that
//! the two operations race closely.
#![allow(clippy::needless_range_loop)]

use crate::Padded;
use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fence {
    None,
    SeqCst,
}

#[derive(Default)]
struct Cell2 {
    a: Padded<AtomicU32>,
    b: Padded<AtomicU32>,
    r1: Padded<AtomicU32>,
    r2: Padded<AtomicU32>,
}

fn barrier(arrived: &AtomicU64, round: u64) {
    arrived.fetch_add(1, Ordering::AcqRel);
    while arrived.load(Ordering::Acquire) < 2 * (round + 1) {
        std::hint::spin_loop();
    }
}

/// Store buffering. Returns the number of rounds, out of `rounds`, in which both loads returned 0.
pub fn store_buffering(store: Ordering, load: Ordering, fence_between: Fence, rounds: usize) -> usize {
    let cells: Vec<Cell2> = (0..rounds).map(|_| Cell2::default()).collect();
    let arrived = AtomicU64::new(0);
    std::thread::scope(|s| {
        let (cells, arrived) = (&cells, &arrived);
        let side = move |first: bool| {
            for i in 0..rounds {
                barrier(arrived, i as u64);
                let c = &cells[i];
                let (mine, theirs, out) = if first { (&c.a.0, &c.b.0, &c.r1.0) } else { (&c.b.0, &c.a.0, &c.r2.0) };
                mine.store(1, store);
                if fence_between == Fence::SeqCst {
                    fence(Ordering::SeqCst);
                }
                out.store(theirs.load(load), Ordering::Relaxed);
            }
        };
        s.spawn(move || side(true));
        s.spawn(move || side(false));
    });
    cells.iter().filter(|c| c.r1.0.load(Ordering::Relaxed) == 0 && c.r2.0.load(Ordering::Relaxed) == 0).count()
}

/// Message passing. Returns the number of rounds in which the reader saw the flag set but the data not yet written.
pub fn message_passing(flag_store: Ordering, flag_load: Ordering, rounds: usize) -> usize {
    let cells: Vec<Cell2> = (0..rounds).map(|_| Cell2::default()).collect();
    let arrived = AtomicU64::new(0);
    std::thread::scope(|s| {
        let (cells, arrived) = (&cells, &arrived);
        s.spawn(move || {
            for i in 0..rounds {
                barrier(arrived, i as u64);
                let c = &cells[i];
                c.a.0.store(1, Ordering::Relaxed); // data
                c.b.0.store(1, flag_store); // flag
            }
        });
        s.spawn(move || {
            for i in 0..rounds {
                barrier(arrived, i as u64);
                let c = &cells[i];
                let flag = c.b.0.load(flag_load);
                let data = c.a.0.load(Ordering::Relaxed);
                // Record only the bad case: flag seen, data not.
                c.r1.0.store((flag == 1 && data == 0) as u32, Ordering::Relaxed);
            }
        });
    });
    cells.iter().filter(|c| c.r1.0.load(Ordering::Relaxed) == 1).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::*;

    #[test]
    fn seqcst_forbids_store_buffering() {
        assert_eq!(store_buffering(SeqCst, SeqCst, Fence::None, 100_000), 0);
    }

    #[test]
    fn a_seqcst_fence_between_relaxed_operations_forbids_it_too() {
        assert_eq!(store_buffering(Relaxed, Relaxed, Fence::SeqCst, 100_000), 0);
    }

    #[test]
    fn release_acquire_allows_store_buffering_and_x86_shows_it() {
        // Allowed by the model, and visible on hardware with a store buffer. Needs two cores that run at once.
        if std::thread::available_parallelism().map_or(1, |n| n.get()) < 2 || !cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
            return;
        }
        let seen = (0..5).map(|_| store_buffering(Release, Acquire, Fence::None, 200_000)).max().unwrap();
        assert!(seen > 0, "expected the allowed outcome to appear at least once in 1,000,000 rounds");
    }

    #[test]
    fn release_acquire_forbids_message_passing_reordering() {
        assert_eq!(message_passing(Release, Acquire, 100_000), 0);
    }
}
