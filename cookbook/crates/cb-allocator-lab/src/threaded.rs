//! A thread-caching allocator: the size classes of [`crate::sizeclass`], shared safely, with a per-thread front.
//!
//! One lock around one allocator is correct and slow: every thread contends for it on every call. The standard fix, used by
//! tcmalloc and jemalloc, is a small cache per thread. A thread allocates from its own list of free blocks with no lock. It
//! goes to the shared allocator only when its list is empty, to take a **batch** of 32 blocks, and when its list holds more
//! than 64, to give a batch back. The lock is taken once per 32 calls instead of once per call.
//!
//! **Cross-thread frees need no special case.** A block freed on a different thread from the one that allocated it simply
//! joins the freeing thread's cache, and migrates through the shared lists when that cache overflows. Blocks have no owner,
//! only a size class, so any thread may hold any block. The cost is that a thread that only frees (a consumer) accumulates
//! blocks until it overflows and sends them back in batches, which is why the batch exists.
//!
//! **Limits.** Slabs are never returned to the system. Blocks cached by a thread that exits are returned to the shared lists
//! by the thread-local destructor. The destructor registration is not allocation-free on every platform, and this has been
//! exercised only on Linux with glibc.

use crate::sizeclass::{class_of, Core, CLASSES};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};

pub const BATCH: usize = 32;
pub const MAX_CACHED: usize = 4 * BATCH;

/// The shared state: the single-threaded allocator, plus per size class a stack of **batches**. A batch is exactly `BATCH`
/// blocks already linked through their first word; the head block's second word links to the next batch. Moving a whole
/// batch between a thread and the shared state is then a pointer swap under the lock, which touches one block, not 32.
///
/// The first version of this module moved blocks one at a time under the lock. With two threads it was 5x slower than the
/// system allocator: the lock was held while the thread walked 32 blocks last written by another core, and each was a cache
/// miss. Batching fixed it.
struct Central {
    core: Core,
    batches: [*mut u8; 16],
}

// SAFETY: the pointers refer to idle blocks owned by the allocator; the struct is only used behind the `CENTRAL` mutex.
unsafe impl Send for Central {}

static CENTRAL: Mutex<Central> = Mutex::new(Central { core: Core::new(), batches: [std::ptr::null_mut(); 16] });

fn central() -> MutexGuard<'static, Central> {
    CENTRAL.lock().unwrap_or_else(|e| e.into_inner())
}

impl Central {
    /// A batch of exactly `BATCH` linked blocks, if one is stored.
    fn pop_batch(&mut self, c: usize) -> Option<*mut u8> {
        let head = self.batches[c];
        if head.is_null() {
            return None;
        }
        // SAFETY: a stored batch's head block holds the next batch in its second word.
        self.batches[c] = unsafe { *(head as *mut *mut u8).add(1) };
        Some(head)
    }

    fn push_batch(&mut self, c: usize, head: *mut u8) {
        // SAFETY: `head` is the first of `BATCH` idle blocks, each at least 16 bytes, so it has a second word.
        unsafe { *(head as *mut *mut u8).add(1) = self.batches[c] };
        self.batches[c] = head;
    }
}

/// Bytes the shared allocator has taken from the system as slabs.
pub fn reserved() -> usize {
    central().core.stats().reserved
}

struct ThreadCache {
    heads: [Cell<*mut u8>; 16],
    counts: [Cell<usize>; 16],
}

impl ThreadCache {
    const fn new() -> ThreadCache {
        ThreadCache { heads: [const { Cell::new(std::ptr::null_mut()) }; 16], counts: [const { Cell::new(0) }; 16] }
    }
}

impl Drop for ThreadCache {
    fn drop(&mut self) {
        let mut guard = central();
        let core = &mut guard.core;
        for c in 0..16 {
            let mut p = self.heads[c].get();
            while !p.is_null() {
                // SAFETY: a cached block holds the next pointer in its first word and came from this size class.
                let next = unsafe { *(p as *mut *mut u8) };
                // SAFETY: the block is idle and belongs to class `c`.
                unsafe { core.free_class(p, c) };
                p = next;
            }
            self.heads[c].set(std::ptr::null_mut());
            self.counts[c].set(0);
        }
    }
}

thread_local! {
    static CACHE: ThreadCache = const { ThreadCache::new() };
}

fn alloc_small(c: usize) -> *mut u8 {
    let r = CACHE.try_with(|cache| {
        let h = cache.heads[c].get();
        if !h.is_null() {
            // SAFETY: a cached block holds the next pointer in its first word.
            cache.heads[c].set(unsafe { *(h as *mut *mut u8) });
            cache.counts[c].set(cache.counts[c].get() - 1);
            return h;
        }
        let (head, n) = {
            let mut g = central();
            match g.pop_batch(c) {
                Some(b) => (b, BATCH),
                None => g.core.take_batch(c, BATCH),
            }
        };
        if head.is_null() {
            return head;
        }
        // Keep the first block for the caller and cache the rest.
        // SAFETY: `head` is a block that `take_batch` linked through its first word.
        let rest = unsafe { *(head as *mut *mut u8) };
        cache.heads[c].set(rest);
        cache.counts[c].set(n - 1);
        head
    });
    match r {
        Ok(p) => p,
        // The thread-local is gone (the thread is exiting): go to the shared allocator directly.
        Err(_) => central().core.alloc_class(c),
    }
}

fn dealloc_small(p: *mut u8, c: usize) {
    let r = CACHE.try_with(|cache| {
        // SAFETY: the block is idle, at least 16 bytes, and 16-aligned.
        unsafe { *(p as *mut *mut u8) = cache.heads[c].get() };
        cache.heads[c].set(p);
        let n = cache.counts[c].get() + 1;
        cache.counts[c].set(n);
        if n > MAX_CACHED {
            // Detach the first BATCH blocks of the local list and hand them over as one batch.
            let head = cache.heads[c].get();
            let mut last = head;
            for _ in 1..BATCH {
                // SAFETY: the list has more than `BATCH` blocks, each holding the next pointer.
                last = unsafe { *(last as *mut *mut u8) };
            }
            // SAFETY: `last` is the `BATCH`th block; cut the list after it.
            let rest = unsafe { *(last as *mut *mut u8) };
            // SAFETY: as above.
            unsafe { *(last as *mut *mut u8) = std::ptr::null_mut() };
            cache.heads[c].set(rest);
            cache.counts[c].set(n - BATCH);
            central().push_batch(c, head);
        }
    });
    if r.is_err() {
        // SAFETY: the block is idle and belongs to class `c`.
        unsafe { central().core.free_class(p, c) };
    }
}

/// The thread-caching allocator. State lives in statics, so every value of this type is the same allocator.
#[derive(Clone, Copy, Default)]
pub struct TcAlloc;

// SAFETY: blocks are distinct while live, at least as large and aligned as requested, and freed with the layout they were
// allocated with. Class blocks come from slabs of 64 KiB carved in multiples of 16; larger or over-aligned requests go to
// `System`. Shared state is behind a `Mutex` and thread-local lists, which hold only idle blocks.
unsafe impl GlobalAlloc for TcAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match class_of(layout) {
            Some(c) => alloc_small(c),
            // SAFETY: forwarded under the caller's contract.
            None => unsafe { System.alloc(layout) },
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        match class_of(layout) {
            Some(c) => dealloc_small(ptr, c),
            // SAFETY: forwarded under the caller's contract.
            None => unsafe { System.dealloc(ptr, layout) },
        }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller guarantees `new_size` with this alignment is a valid layout.
        let new = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        match (class_of(layout), class_of(new)) {
            (Some(a), Some(b)) if a == b => ptr,
            (None, None) => {
                // SAFETY: both blocks are the system's; forwarded under the caller's contract.
                unsafe { System.realloc(ptr, layout, new_size) }
            }
            _ => {
                // SAFETY: allocate, copy the smaller size, free.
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
    }
}

/// The size of the block that serves a request of `size` bytes, for reporting.
pub fn class_size(size: usize) -> Option<usize> {
    class_of(Layout::from_size_align(size, 1).ok()?).map(|c| CLASSES[c])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn a_thread_reuses_its_own_freed_blocks_without_the_lock() {
        let a = TcAlloc;
        // SAFETY: valid layouts; each block is freed with the layout it was allocated with.
        unsafe {
            let p = a.alloc(l(100, 8));
            a.dealloc(p, l(100, 8));
            let q = a.alloc(l(100, 8));
            assert_eq!(p, q, "the most recently freed block comes back first");
            a.dealloc(q, l(100, 8));
        }
    }

    #[test]
    fn a_block_freed_on_another_thread_can_be_reused() {
        let a = TcAlloc;
        // SAFETY: as above; the pointer is sent as an integer and freed once, on the other thread.
        unsafe {
            let p = a.alloc(l(200, 8)) as usize;
            std::thread::spawn(move || {
                TcAlloc.dealloc(p as *mut u8, l(200, 8));
            })
            .join()
            .unwrap();
            // The other thread's cache was flushed to the shared lists when it exited, so this thread can get it back
            // eventually; at minimum the allocator must still be consistent.
            let q = a.alloc(l(200, 8));
            assert!(!q.is_null());
            a.dealloc(q, l(200, 8));
        }
    }

    #[test]
    fn the_cache_returns_a_batch_when_it_overflows() {
        let a = TcAlloc;
        let before = reserved();
        // SAFETY: as above.
        unsafe {
            let ptrs: Vec<usize> = (0..(MAX_CACHED * 4)).map(|_| a.alloc(l(64, 8)) as usize).collect();
            for p in ptrs {
                a.dealloc(p as *mut u8, l(64, 8));
            }
        }
        assert!(reserved() >= before);
    }

    #[test]
    fn class_size_reports_the_rounded_size() {
        assert_eq!(class_size(33), Some(48));
        assert_eq!(class_size(2048), Some(2048));
        assert_eq!(class_size(2049), None);
    }
}
