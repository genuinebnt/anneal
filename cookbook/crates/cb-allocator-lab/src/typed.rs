//! A typed arena: stable addresses, bump-fast allocation, and the destructors run.
//!
//! Elements of one type `T` are stored in chunks that never move, so a `&T` stays valid while later elements are added.
//! Chunks double in size. When the arena is dropped every element is dropped, in allocation order. This is what the untyped
//! [`crate::bump::Bump`] does not do, and the reason a graph of nodes that own heap data belongs here.

use std::cell::{Cell, RefCell};
use std::mem::MaybeUninit;

pub struct TypedArena<T> {
    chunks: RefCell<Vec<Box<[MaybeUninit<T>]>>>,
    /// How many slots of the newest chunk are initialized.
    used: Cell<usize>,
    len: Cell<usize>,
}

impl<T> Default for TypedArena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> TypedArena<T> {
    pub fn new() -> Self {
        TypedArena { chunks: RefCell::new(Vec::new()), used: Cell::new(0), len: Cell::new(0) }
    }

    pub fn len(&self) -> usize {
        self.len.get()
    }

    pub fn is_empty(&self) -> bool {
        self.len.get() == 0
    }

    /// Stores `value` and returns a reference that lives as long as the arena.
    #[allow(clippy::mut_from_ref)]
    pub fn alloc(&self, value: T) -> &mut T {
        let mut chunks = self.chunks.borrow_mut();
        let full = chunks.last().is_none_or(|c| self.used.get() == c.len());
        if full {
            let size = chunks.last().map_or(4, |c| c.len() * 2);
            chunks.push((0..size).map(|_| MaybeUninit::uninit()).collect());
            self.used.set(0);
        }
        let chunk = chunks.last_mut().unwrap();
        let slot: *mut MaybeUninit<T> = &mut chunk[self.used.get()];
        self.used.set(self.used.get() + 1);
        self.len.set(self.len.get() + 1);
        // SAFETY: `slot` points into a boxed slice that is never moved or freed until the arena drops, and the slot has
        // not been handed out before, so the returned reference is the only one to it. Extending its lifetime to `&self`
        // is sound for the same reason.
        unsafe { (*slot).write(value) }
    }
}

impl<T> Drop for TypedArena<T> {
    fn drop(&mut self) {
        let chunks = self.chunks.get_mut();
        let n = chunks.len();
        for (i, c) in chunks.iter_mut().enumerate() {
            let init = if i + 1 == n { self.used.get() } else { c.len() };
            for slot in &mut c[..init] {
                // SAFETY: exactly the first `init` slots of each chunk were written by `alloc` and not dropped since.
                unsafe { slot.assume_init_drop() };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    struct Noisy(Rc<Cell<usize>>);
    impl Drop for Noisy {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn every_element_is_dropped_exactly_once_across_chunk_boundaries() {
        for n in [0usize, 1, 3, 4, 5, 11, 12, 13, 100, 1000] {
            let count = Rc::new(Cell::new(0));
            {
                let a = TypedArena::new();
                for _ in 0..n {
                    a.alloc(Noisy(count.clone()));
                }
                assert_eq!(a.len(), n);
                assert_eq!(count.get(), 0, "nothing dropped while the arena lives");
            }
            assert_eq!(count.get(), n, "n = {n}");
        }
    }

    #[test]
    fn references_stay_valid_while_the_arena_grows() {
        let a = TypedArena::new();
        let first = a.alloc(String::from("first"));
        let addr = first as *const String;
        let mut last = None;
        for i in 0..500 {
            last = Some(a.alloc(format!("item {i}")));
        }
        assert_eq!(first, "first");
        assert_eq!(first as *const String, addr);
        assert_eq!(last.unwrap(), "item 499");
    }

    #[test]
    fn the_untyped_bump_arena_leaks_what_the_typed_one_frees() {
        let count = Rc::new(Cell::new(0));
        {
            let b = crate::bump::Bump::new(256);
            for _ in 0..10 {
                b.alloc_val(Noisy(count.clone()));
            }
        }
        assert_eq!(count.get(), 0, "Bump never runs destructors");
    }
}
