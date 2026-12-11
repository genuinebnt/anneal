use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// What `measure` saw: allocations made, and bytes requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocs {
    pub count: u64,
    pub bytes: u64,
}

pub struct Counting;

#[global_allocator]
static GLOBAL: Counting = Counting;

thread_local! {
    // `const` initialisation: no lazy setup, so the allocator can touch it without allocating.
    static SEEN: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn note(bytes: usize) {
    // `try_with`: an allocation can happen while this thread's locals are being torn down.
    let _ = SEEN.try_with(|s| {
        let (c, b) = s.get();
        s.set((c + 1, b + bytes as u64));
    });
}

fn now() -> (u64, u64) {
    SEEN.try_with(|s| s.get()).unwrap_or((0, 0))
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note(layout.size());
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        System.realloc(ptr, layout, new_size)
    }
}

/// Runs `f` and returns its result with the heap allocations `f` made on this thread.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, Allocs) {
    let before = now();
    let r = f();
    let after = now();
    (
        r,
        Allocs {
            count: after.0 - before.0,
            bytes: after.1 - before.1,
        },
    )
}
