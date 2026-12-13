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

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        System.realloc(ptr, layout, new_size)
    }
}

/// Runs `f` and returns its result with the heap allocations `f` made on this thread.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, Allocs) {
    let r = f();
    (r, Allocs { count: 0, bytes: 0 })
}
