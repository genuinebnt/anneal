//! A size-class allocator: round each request up to one of sixteen sizes, and keep a free list per size.
//!
//! Requests of 2,048 bytes or less, with alignment at most 16, are served from 64 KiB **slabs**. A slab is carved a block
//! at a time, in the size of the class that asked, and a freed block goes onto its class's list and is handed out again
//! first. There is no header on a block: `dealloc` is given the `Layout`, so it finds the class from the size. Anything
//! larger or more strictly aligned goes to the system allocator.
//!
//! The trade is explicit. Alloc and free are a handful of instructions. The cost is **internal fragmentation** (a 33-byte
//! request takes a 48-byte block) and **external fragmentation** across classes (a free 48-byte block cannot serve a
//! 64-byte request, and a slab is never returned to the system). [`Stats`] measures both.

use std::alloc::{GlobalAlloc, Layout, System};

pub const CLASSES: [usize; 16] = [16, 32, 48, 64, 80, 96, 112, 128, 192, 256, 384, 512, 768, 1024, 1536, 2048];
pub const SLAB: usize = 64 * 1024;
pub const MAX_SMALL: usize = 2048;
pub const MAX_ALIGN: usize = 16;

/// `TABLE[(size + 15) / 16]` is the class index for a size up to 2,048.
const TABLE: [u8; 129] = {
    let mut t = [0u8; 129];
    let mut i = 0;
    while i < 129 {
        let size = i * 16;
        let mut c = 0;
        while c < 16 && CLASSES[c] < size {
            c += 1;
        }
        t[i] = if c == 16 { 15 } else { c as u8 };
        i += 1;
    }
    t
};

/// The class index for `layout`, or `None` if it goes to the system allocator.
#[inline]
pub fn class_of(layout: Layout) -> Option<usize> {
    if layout.size() <= MAX_SMALL && layout.align() <= MAX_ALIGN {
        Some(TABLE[layout.size().div_ceil(16)] as usize)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Bytes requested by callers and not yet freed.
    pub requested: usize,
    /// Bytes in the blocks handed out and not yet freed (the request rounded up to its class).
    pub live: usize,
    /// Bytes taken from the system as slabs. Never returned.
    pub reserved: usize,
    /// Bytes sitting on free lists, ready for reuse.
    pub free: usize,
}

impl Stats {
    /// Share of live bytes that is rounding: `(live - requested) / live`.
    pub fn internal_fragmentation(&self) -> f64 {
        if self.live == 0 {
            0.0
        } else {
            (self.live - self.requested) as f64 / self.live as f64
        }
    }

    /// Share of reserved bytes that holds no live data: `1 - live / reserved`.
    pub fn unused_share(&self) -> f64 {
        if self.reserved == 0 {
            0.0
        } else {
            1.0 - self.live as f64 / self.reserved as f64
        }
    }
}

/// The allocator state. Not thread-safe; [`crate::threaded`] wraps it in a lock and adds per-thread caches.
pub struct Core {
    free: [*mut u8; 16],
    free_blocks: [usize; 16],
    cursor: *mut u8,
    end: *mut u8,
    stats: Stats,
}

// SAFETY: `Core` owns the memory its pointers refer to and has no thread affinity; the wrappers that share it lock it.
unsafe impl Send for Core {}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

impl Core {
    pub const fn new() -> Core {
        Core { free: [std::ptr::null_mut(); 16], free_blocks: [0; 16], cursor: std::ptr::null_mut(), end: std::ptr::null_mut(), stats: Stats { requested: 0, live: 0, reserved: 0, free: 0 } }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn new_slab(&mut self) -> bool {
        // SAFETY: a valid non-zero layout; slabs are aligned to their size so every block is aligned to 16.
        let p = unsafe { System.alloc(Layout::from_size_align_unchecked(SLAB, SLAB)) };
        if p.is_null() {
            return false;
        }
        self.cursor = p;
        // SAFETY: `p` is the start of a `SLAB`-byte allocation.
        self.end = unsafe { p.add(SLAB) };
        self.stats.reserved += SLAB;
        true
    }

    /// One block of class `c`: a recycled one if the list has any, otherwise the next bytes of the current slab.
    pub fn alloc_class(&mut self, c: usize) -> *mut u8 {
        let head = self.free[c];
        if !head.is_null() {
            // SAFETY: a block on the free list holds the pointer to the next one in its first word.
            self.free[c] = unsafe { *(head as *mut *mut u8) };
            self.free_blocks[c] -= 1;
            self.stats.free -= CLASSES[c];
            return head;
        }
        let size = CLASSES[c];
        if (self.end as usize) - (self.cursor as usize) < size && !self.new_slab() {
            return std::ptr::null_mut();
        }
        let p = self.cursor;
        // SAFETY: the check above guarantees `size` bytes remain in the slab.
        self.cursor = unsafe { p.add(size) };
        p
    }

    /// Returns a block of class `c` to its free list.
    ///
    /// # Safety
    /// `p` must have come from `alloc_class(c)` on this `Core` (or one that shared its slabs) and not be in use.
    pub unsafe fn free_class(&mut self, p: *mut u8, c: usize) {
        // SAFETY: the block is at least 16 bytes and 16-aligned, so its first word can hold a pointer.
        unsafe { *(p as *mut *mut u8) = self.free[c] };
        self.free[c] = p;
        self.free_blocks[c] += 1;
        self.stats.free += CLASSES[c];
    }

    /// Takes up to `n` blocks of class `c` from the free list, linked together; returns the head and the count.
    pub fn take_batch(&mut self, c: usize, n: usize) -> (*mut u8, usize) {
        let mut head: *mut u8 = std::ptr::null_mut();
        let mut got = 0;
        while got < n {
            let b = self.alloc_class(c);
            if b.is_null() {
                break;
            }
            // SAFETY: `b` is a fresh block of at least 16 bytes.
            unsafe { *(b as *mut *mut u8) = head };
            head = b;
            got += 1;
        }
        (head, got)
    }

    pub fn record_alloc(&mut self, requested: usize, c: usize) {
        self.stats.requested += requested;
        self.stats.live += CLASSES[c];
    }

    pub fn record_free(&mut self, requested: usize, c: usize) {
        self.stats.requested -= requested;
        self.stats.live -= CLASSES[c];
    }

    /// Allocates `layout`: from a class if it qualifies, from the system otherwise. Null on failure.
    pub fn alloc(&mut self, layout: Layout) -> *mut u8 {
        match class_of(layout) {
            Some(c) => {
                let p = self.alloc_class(c);
                if !p.is_null() {
                    self.record_alloc(layout.size(), c);
                }
                p
            }
            // SAFETY: forwarded unchanged to the system allocator.
            None => unsafe { System.alloc(layout) },
        }
    }

    /// # Safety
    /// `p` must have been returned by `alloc(layout)` on this `Core` with the same `layout`, and not freed since.
    pub unsafe fn dealloc(&mut self, p: *mut u8, layout: Layout) {
        match class_of(layout) {
            Some(c) => {
                self.record_free(layout.size(), c);
                // SAFETY: by the contract, `p` is a live block of this class.
                unsafe { self.free_class(p, c) };
            }
            // SAFETY: by the contract, `p` came from the system allocator with this layout.
            None => unsafe { System.dealloc(p, layout) },
        }
    }
}

/// A single-threaded allocator with interior mutability, so it can be used through `&self` like `GlobalAlloc`. It is
/// `!Sync`, which the compiler enforces.
pub struct SizeClass(std::cell::UnsafeCell<Core>);

impl Default for SizeClass {
    fn default() -> Self {
        Self::new()
    }
}

impl SizeClass {
    pub const fn new() -> SizeClass {
        SizeClass(std::cell::UnsafeCell::new(Core::new()))
    }

    pub fn stats(&self) -> Stats {
        // SAFETY: `SizeClass` is `!Sync` and no reference into the core outlives a call, so access is exclusive.
        unsafe { (*self.0.get()).stats() }
    }
}

// SAFETY: every method upholds the `GlobalAlloc` contract: returned blocks are distinct, live until freed, at least as
// large and as aligned as asked, and freeing needs the same layout. `SizeClass` is `!Sync`, so there is one thread at a time.
unsafe impl GlobalAlloc for SizeClass {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: exclusive access, as above.
        unsafe { (*self.0.get()).alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded under the caller's `GlobalAlloc` contract.
        unsafe { (*self.0.get()).dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `new_size` with the same alignment is a valid layout by the caller's contract.
        let new = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        if let (Some(a), Some(b)) = (class_of(layout), class_of(new)) {
            if a == b {
                // Same class: the block already has room. Only the bookkeeping changes.
                // SAFETY: exclusive access, as above.
                let core = unsafe { &mut *self.0.get() };
                core.record_free(layout.size(), a);
                core.record_alloc(new_size, b);
                return ptr;
            }
        }
        // SAFETY: allocate, copy the smaller size, free; each step under the caller's contract.
        unsafe {
            let np = self.alloc(new);
            if !np.is_null() {
                std::ptr::copy_nonoverlapping(ptr, np, layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
            np
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn the_table_maps_every_size_to_the_smallest_class_that_fits() {
        for size in 0..=2048usize {
            let c = class_of(l(size, 1)).unwrap();
            assert!(CLASSES[c] >= size, "size {size} in class {}", CLASSES[c]);
            if c > 0 {
                assert!(CLASSES[c - 1] < size.max(1) || size == 0, "size {size} fits a smaller class");
            }
        }
        assert_eq!(class_of(l(2049, 1)), None);
        assert_eq!(class_of(l(8, 32)), None);
        assert_eq!(class_of(l(0, 1)), Some(0));
        assert_eq!(class_of(l(17, 16)), Some(1));
    }

    #[test]
    fn every_class_size_is_a_multiple_of_sixteen() {
        assert!(CLASSES.iter().all(|c| c % 16 == 0));
        assert!(CLASSES.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_freed_block_is_handed_out_again_first() {
        let a = SizeClass::new();
        // SAFETY: layouts are valid and every block is freed with the layout it was allocated with.
        unsafe {
            let p = a.alloc(l(40, 8));
            a.dealloc(p, l(40, 8));
            let q = a.alloc(l(33, 8)); // same class (48)
            assert_eq!(p, q);
            a.dealloc(q, l(33, 8));
        }
    }

    #[test]
    fn stats_track_requested_live_reserved_and_free() {
        let a = SizeClass::new();
        // SAFETY: as above.
        unsafe {
            let p = a.alloc(l(33, 8));
            let s = a.stats();
            assert_eq!((s.requested, s.live, s.reserved), (33, 48, SLAB));
            assert!((s.internal_fragmentation() - 15.0 / 48.0).abs() < 1e-9);
            a.dealloc(p, l(33, 8));
            let s = a.stats();
            assert_eq!((s.requested, s.live, s.free), (0, 0, 48));
        }
    }

    #[test]
    fn large_and_over_aligned_requests_go_to_the_system() {
        let a = SizeClass::new();
        // SAFETY: as above.
        unsafe {
            let big = a.alloc(l(10_000, 8));
            let aligned = a.alloc(l(64, 64));
            assert!(!big.is_null() && !aligned.is_null());
            assert_eq!(aligned as usize % 64, 0);
            assert_eq!(a.stats().reserved, 0, "no slab was needed");
            a.dealloc(big, l(10_000, 8));
            a.dealloc(aligned, l(64, 64));
        }
    }

    #[test]
    fn realloc_within_a_class_keeps_the_pointer_and_across_classes_keeps_the_bytes() {
        let a = SizeClass::new();
        // SAFETY: as above; `realloc` is given the layout the block was allocated with.
        unsafe {
            let p = a.alloc(l(20, 8));
            for i in 0..20 {
                *p.add(i) = i as u8;
            }
            let q = a.realloc(p, l(20, 8), 30); // class 32 either way
            assert_eq!(p, q);
            let r = a.realloc(q, l(30, 8), 500);
            for i in 0..20 {
                assert_eq!(*r.add(i), i as u8);
            }
            a.dealloc(r, l(500, 8));
        }
    }

    #[test]
    fn a_slab_runs_out_and_a_second_one_is_taken() {
        let a = SizeClass::new();
        let mut ptrs = Vec::new();
        // SAFETY: as above.
        unsafe {
            for _ in 0..(SLAB / 2048 + 1) {
                ptrs.push(a.alloc(l(2048, 8)));
            }
            assert_eq!(a.stats().reserved, 2 * SLAB);
            for p in ptrs {
                a.dealloc(p, l(2048, 8));
            }
        }
    }
}
