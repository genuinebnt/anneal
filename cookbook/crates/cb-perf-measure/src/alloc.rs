//! A counting allocator: how many times did this code ask the allocator for memory, and how many bytes?
//!
//! Install it in a binary or an integration test with
//!
//! ```ignore
//! #[global_allocator]
//! static A: perf_measure::alloc::CountingAlloc = perf_measure::alloc::CountingAlloc;
//! ```
//!
//! Counts are per thread, so other threads (the test harness, a background worker) do not disturb a measurement.
//! A count is the most stable number in performance work: it does not change with the machine, the load or the clock,
//! so a test can assert it exactly. Allocation count is not time, but in a hot loop each allocation costs 20 to 100 ns
//! plus a cache miss, and the free is another cost.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    // `const` initialisation means no lazy setup and no allocation inside the allocator.
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

pub struct CountingAlloc;

// SAFETY: every method forwards to `System`, which upholds the `GlobalAlloc` contract; the counters are thread-local
// `Cell`s of integers that never allocate or panic.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        bump(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        bump(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        bump(new); // a growing realloc is an allocation request as far as cost goes
        unsafe { System.realloc(p, l, new) }
    }
}

fn bump(bytes: usize) {
    ALLOCS.with(|c| c.set(c.get() + 1));
    BYTES.with(|c| c.set(c.get() + bytes as u64));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub allocs: u64,
    pub bytes: u64,
}

/// Runs `f` and returns its value with this thread's allocation count and bytes. Needs `CountingAlloc` installed;
/// without it the counts are zero.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, Counts) {
    let (a0, b0) = (ALLOCS.with(Cell::get), BYTES.with(Cell::get));
    let r = f();
    let (a1, b1) = (ALLOCS.with(Cell::get), BYTES.with(Cell::get));
    (r, Counts { allocs: a1 - a0, bytes: b1 - b0 })
}
