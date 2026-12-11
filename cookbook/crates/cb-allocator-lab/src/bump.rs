//! A bump arena: allocation is a pointer increment, and everything is freed at once.
//!
//! The arena owns a list of chunks. `alloc` rounds the cursor up to the requested alignment, checks that the block fits in
//! the current chunk, and moves the cursor past it. If it does not fit a new chunk is started, at least as large as the
//! request. Nothing is freed individually, and **destructors do not run**: a value with a `Drop` impl allocated here leaks
//! its resources unless the caller drops it in place. Use [`crate::typed::TypedArena`] when destructors matter.
//!
//! The arena hands out `&mut T` from `&self`, as `bumpalo` does. That is sound because each call returns memory no earlier
//! call returned, so no two references alias; the cursor is a `Cell`, so the arena is `!Sync`.

use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

struct Chunk {
    ptr: NonNull<u8>,
    layout: Layout,
}

pub struct Bump {
    chunks: RefCell<Vec<Chunk>>,
    cur: Cell<usize>,
    end: Cell<usize>,
    chunk_size: usize,
    allocated: Cell<usize>,
}

impl Bump {
    /// `chunk_size` is the size of the ordinary chunk; a larger request gets a chunk of its own.
    pub fn new(chunk_size: usize) -> Bump {
        Bump { chunks: RefCell::new(Vec::new()), cur: Cell::new(0), end: Cell::new(0), chunk_size: chunk_size.max(64), allocated: Cell::new(0) }
    }

    /// Bytes handed out since creation or the last reset, including alignment padding.
    pub fn allocated(&self) -> usize {
        self.allocated.get()
    }

    /// Bytes obtained from the system.
    pub fn reserved(&self) -> usize {
        self.chunks.borrow().iter().map(|c| c.layout.size()).sum()
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.borrow().len()
    }

    fn new_chunk(&self, need: usize, align: usize) {
        let size = self.chunk_size.max(need + align);
        let layout = Layout::from_size_align(size, 16.max(align)).expect("chunk layout");
        // SAFETY: `layout` has a non-zero size (at least 64).
        let p = unsafe { alloc(layout) };
        let Some(ptr) = NonNull::new(p) else { handle_alloc_error(layout) };
        self.cur.set(ptr.as_ptr() as usize);
        self.end.set(ptr.as_ptr() as usize + size);
        self.chunks.borrow_mut().push(Chunk { ptr, layout });
    }

    /// Returns a block of `layout.size()` bytes aligned to `layout.align()`, valid until the arena is reset or dropped.
    pub fn alloc_layout(&self, layout: Layout) -> NonNull<u8> {
        loop {
            let start = (self.cur.get() + layout.align() - 1) & !(layout.align() - 1);
            if let Some(next) = start.checked_add(layout.size()) {
                if next <= self.end.get() && self.cur.get() != 0 {
                    self.allocated.set(self.allocated.get() + (next - self.cur.get()));
                    self.cur.set(next);
                    // SAFETY: `start` lies inside a live chunk and is non-null.
                    return unsafe { NonNull::new_unchecked(start as *mut u8) };
                }
            }
            self.new_chunk(layout.size(), layout.align());
        }
    }

    /// Moves `value` into the arena. Its destructor will not run.
    #[allow(clippy::mut_from_ref)]
    pub fn alloc_val<T>(&self, value: T) -> &mut T {
        let p = self.alloc_layout(Layout::new::<T>()).as_ptr() as *mut T;
        // SAFETY: `p` is fresh, aligned for `T`, and large enough; no other reference to it exists.
        unsafe {
            p.write(value);
            &mut *p
        }
    }

    /// Copies `src` into the arena.
    #[allow(clippy::mut_from_ref)]
    pub fn alloc_slice_copy<T: Copy>(&self, src: &[T]) -> &mut [T] {
        let p = self.alloc_layout(Layout::array::<T>(src.len()).expect("slice layout")).as_ptr() as *mut T;
        // SAFETY: `p` is fresh, aligned for `T` and holds `src.len()` elements; `T: Copy` so a bit copy is a valid clone.
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), p, src.len());
            std::slice::from_raw_parts_mut(p, src.len())
        }
    }

    /// Copies a string into the arena.
    pub fn alloc_str(&self, s: &str) -> &str {
        let b = self.alloc_slice_copy(s.as_bytes());
        // SAFETY: the bytes were copied from a `&str`.
        unsafe { std::str::from_utf8_unchecked(b) }
    }

    /// Frees every chunk but the newest and rewinds to its start. Taking `&mut self` proves no reference into the arena
    /// is alive, so nothing dangles.
    pub fn reset(&mut self) {
        let mut chunks = self.chunks.borrow_mut();
        if let Some(keep) = chunks.pop() {
            for c in chunks.drain(..) {
                // SAFETY: the chunk was allocated with exactly this layout and no reference to it survives (`&mut self`).
                unsafe { dealloc(c.ptr.as_ptr(), c.layout) };
            }
            self.cur.set(keep.ptr.as_ptr() as usize);
            self.end.set(keep.ptr.as_ptr() as usize + keep.layout.size());
            chunks.push(keep);
        }
        self.allocated.set(0);
    }
}

impl Drop for Bump {
    fn drop(&mut self) {
        for c in self.chunks.borrow_mut().drain(..) {
            // SAFETY: allocated with this layout; the arena is being dropped, so no borrow can outlive it.
            unsafe { dealloc(c.ptr.as_ptr(), c.layout) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_aligned_and_independent() {
        let a = Bump::new(256);
        let x = a.alloc_val(1u8);
        let y = a.alloc_val(2u64);
        let z = a.alloc_val(3u16);
        assert_eq!((*x, *y, *z), (1, 2, 3));
        assert_eq!(y as *const u64 as usize % 8, 0);
        assert_eq!(z as *const u16 as usize % 2, 0);
        *x = 9;
        assert_eq!((*x, *y), (9, 2));
    }

    #[test]
    fn a_request_larger_than_a_chunk_gets_its_own_chunk() {
        let a = Bump::new(128);
        let big = a.alloc_slice_copy(&[7u8; 1000]);
        assert_eq!(big.len(), 1000);
        assert!(big.iter().all(|&b| b == 7));
        assert!(a.reserved() >= 1000);
        let small = a.alloc_val(5u32);
        assert_eq!(*small, 5);
    }

    #[test]
    fn strings_and_slices_round_trip() {
        let a = Bump::new(64);
        let s = a.alloc_str("héllo");
        assert_eq!(s, "héllo");
        let v = a.alloc_slice_copy(&[1u32, 2, 3]);
        assert_eq!(v, &[1, 2, 3]);
        let empty = a.alloc_slice_copy::<u64>(&[]);
        assert!(empty.is_empty());
    }

    #[test]
    fn reset_keeps_one_chunk_and_reuses_it() {
        let mut a = Bump::new(256);
        for _ in 0..100 {
            a.alloc_val([0u8; 64]);
        }
        assert!(a.chunk_count() > 1);
        a.reset();
        assert_eq!(a.chunk_count(), 1);
        assert_eq!(a.allocated(), 0);
        let before = a.reserved();
        a.alloc_val([1u8; 64]);
        assert_eq!(a.reserved(), before);
    }

    #[test]
    fn zero_sized_values_are_fine() {
        let a = Bump::new(64);
        let u = a.alloc_val(());
        assert_eq!(*u, ());
        assert_eq!(a.allocated(), 0);
    }

    #[test]
    fn allocation_counts_padding() {
        let a = Bump::new(256);
        a.alloc_val(1u8);
        a.alloc_val(1u64); // 7 bytes of padding, then 8
        assert!(a.allocated() >= 16);
    }
}
