//! A `GlobalAlloc` wrapper that detects heap overruns and poisons freed memory.
//!
//! `Canary<A>` puts 16 known bytes before and after every block it hands out. When the block is freed it checks them. A write
//! one byte past the end, or before the start, changes a canary and is counted as a violation. The freed block is then
//! filled with `0xDD`, so a read through a stale pointer returns an obviously wrong value instead of plausible old data.
//!
//! It is the same idea as `AddressSanitizer`'s red zones and as the guard bytes of debug heaps, in thirty lines. It catches an
//! overrun at the next free of that block, not at the write; sanitizers catch it at the write, and cost more to do so.

use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const CANARY: u8 = 0xCA;
pub const POISON: u8 = 0xDD;
const GUARD: usize = 16;

pub struct Canary<A> {
    inner: A,
    violations: AtomicUsize,
}

impl<A> Canary<A> {
    pub const fn new(inner: A) -> Self {
        Canary { inner, violations: AtomicUsize::new(0) }
    }

    /// How many blocks, so far, were freed with a damaged canary.
    pub fn violations(&self) -> usize {
        self.violations.load(Ordering::Relaxed)
    }
}

/// The layout of the real block: a front pad that keeps the user pointer aligned, the user bytes, and a back guard.
fn outer(layout: Layout) -> (Layout, usize) {
    let front = layout.align().max(GUARD);
    let size = front + layout.size() + GUARD;
    (Layout::from_size_align(size, layout.align().max(GUARD)).expect("canary layout"), front)
}

// SAFETY: the wrapper adds a fixed pad and forwards to `A`, preserving `GlobalAlloc`'s contract: the pointer it returns is
// `front` bytes into a block of the inner allocator, aligned to `layout.align()` because `front` is a multiple of it.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Canary<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let (o, front) = outer(layout);
        // SAFETY: forwarded; `o` has a non-zero size.
        let base = unsafe { self.inner.alloc(o) };
        if base.is_null() {
            return base;
        }
        // SAFETY: `base` has `front + size + GUARD` bytes, so both guard ranges and the user range are inside it.
        unsafe {
            std::ptr::write_bytes(base.add(front - GUARD), CANARY, GUARD);
            std::ptr::write_bytes(base.add(front + layout.size()), CANARY, GUARD);
            base.add(front)
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let (o, front) = outer(layout);
        // SAFETY: `ptr` was returned by `alloc`, so `front` bytes before it is the start of the inner block.
        unsafe {
            let base = ptr.sub(front);
            let before = std::slice::from_raw_parts(base.add(front - GUARD), GUARD);
            let after = std::slice::from_raw_parts(ptr.add(layout.size()), GUARD);
            if before.iter().chain(after).any(|&b| b != CANARY) {
                self.violations.fetch_add(1, Ordering::Relaxed);
            }
            std::ptr::write_bytes(ptr, POISON, layout.size());
            self.inner.dealloc(base, o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::System;

    fn l(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn a_well_behaved_program_raises_no_violations_and_pointers_are_aligned() {
        let a = Canary::new(System);
        // SAFETY: valid layouts; each block is freed once with its layout.
        unsafe {
            for align in [1usize, 2, 8, 16, 64, 256] {
                let p = a.alloc(l(100, align));
                assert_eq!(p as usize % align, 0);
                std::ptr::write_bytes(p, 1, 100);
                a.dealloc(p, l(100, align));
            }
        }
        assert_eq!(a.violations(), 0);
    }

    #[test]
    fn a_write_one_byte_past_the_end_is_caught_at_free() {
        let a = Canary::new(System);
        // SAFETY: the out-of-bounds write stays inside the canary guard, which belongs to the allocation, so it is memory
        // we own; it is exactly the kind of bug the wrapper detects.
        unsafe {
            let p = a.alloc(l(32, 8));
            *p.add(32) = 0;
            a.dealloc(p, l(32, 8));
        }
        assert_eq!(a.violations(), 1);
    }

    #[test]
    fn a_write_before_the_start_is_caught_too() {
        let a = Canary::new(System);
        // SAFETY: as above, the byte before the block is in the front guard.
        unsafe {
            let p = a.alloc(l(32, 8));
            *p.sub(1) = 0;
            a.dealloc(p, l(32, 8));
        }
        assert_eq!(a.violations(), 1);
    }

    /// An inner allocator that records the bytes of each block at the moment it is freed.
    struct Spy {
        seen: std::sync::Mutex<Vec<u8>>,
    }

    // SAFETY: forwards to `System`; the only addition is a read of the block's own bytes just before it is freed.
    unsafe impl GlobalAlloc for Spy {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            // SAFETY: forwarded.
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            // SAFETY: the block is live until the forwarded `dealloc` below, and `l.size()` bytes long.
            *self.seen.lock().unwrap() = unsafe { std::slice::from_raw_parts(p, l.size()) }.to_vec();
            // SAFETY: forwarded.
            unsafe { System.dealloc(p, l) }
        }
    }

    #[test]
    fn freed_memory_is_poisoned_and_the_guards_surround_it() {
        let a = Canary::new(Spy { seen: std::sync::Mutex::new(Vec::new()) });
        // SAFETY: a valid layout, freed once.
        unsafe {
            let p = a.alloc(l(8, 8));
            *p = 7;
            a.dealloc(p, l(8, 8));
        }
        let seen = a.inner.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 16 + 8 + 16);
        assert!(seen[..16].iter().all(|&b| b == CANARY), "front guard");
        assert!(seen[16..24].iter().all(|&b| b == POISON), "user bytes are poisoned");
        assert!(seen[24..].iter().all(|&b| b == CANARY), "back guard");
    }

    #[test]
    fn the_fuzzer_finds_no_violation_in_a_correct_workload() {
        let a = Canary::new(System);
        crate::model::fuzz(&a, 20_000, 5, 100).unwrap();
        assert_eq!(a.violations(), 0);
    }
}
