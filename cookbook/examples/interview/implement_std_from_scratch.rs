//! RECIPE 632 (interview): "implement it yourself" Rust questions: `MyVec<T>` from raw allocation: growth, insert/remove, drain, Deref to a slice, and a Drop that drops each element once.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch
//! COMMON USES: understanding `Vec`, custom collections over a raw buffer, `ptr::read`/`ptr::write`, panic-safe length updates.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! See also: examples/interview/rust_unsafe_memory_layout_qa.rs, examples/interview/linked_lists_in_rust.rs, examples/language/implementing_std_traits.rs
//! Part 1 of 8 of the "implement it yourself" questions. Next: implement_std_from_scratch_box_and_rc.rs (Q2-Q3).
//!
//! QUESTION BANK
//! Q1. Implement `MyVec<T>`: growth, push/pop/insert/remove, drain, Deref to a slice, and a Drop that drops each element exactly once. [Hard] [asked: very common]

use std::alloc::{self, Layout};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ops::{Deref, DerefMut, Range};
use std::ptr::{self, NonNull};
use std::rc::Rc;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift and a drop-counting element type.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
/// Element whose Drop appends its id to a shared log: a leak shows up as a missing id, a double drop as a duplicate.
struct D {
    id: u32,
    log: Rc<RefCell<Vec<u32>>>,
}
impl Drop for D {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.id);
    }
}
fn assert_each_dropped_once(log: &RefCell<Vec<u32>>, created: u32) {
    let mut l = log.borrow().clone();
    l.sort_unstable();
    assert_eq!(
        l,
        (0..created).collect::<Vec<_>>(),
        "every created element must be dropped exactly once"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Implement `MyVec<T>`.
// Layout: `ptr: NonNull<T>` to a heap buffer, `cap` slots allocated, `len` initialized. Slots `len..cap` are UNINITIALIZED memory, which is
// why you cannot use `*ptr.add(i) = v` for them (it would drop the garbage "old value"): use `ptr::write`. Growth doubles (amortized O(1)
// push); `realloc` moves the buffer. insert/remove shift with `ptr::copy` (memmove: ranges overlap). Drop runs `drop_in_place` on the
// initialized slice, then frees the buffer. Deref to `[T]` gives indexing, iteration, sort, len, etc. for free.
// Rust wrinkle: (1) the `len` field IS the safety invariant: decrement before `ptr::read` in pop/remove so a panic cannot cause a double drop.
// (2) `drain` shrinks `len` to the range start FIRST (leak amplification: if the Drain is leaked, the tail leaks but nothing is double-dropped),
// and `Drain::drop` drops unread items and slides the tail back. (3) Zero-sized types need special handling; this version rejects them.
// (4) `PhantomData<T>` tells dropck we own T; `unsafe impl Send/Sync` are manual because `NonNull` is neither.
// Interviewer is testing: alloc/realloc/Layout, uninitialized memory discipline, panic safety of len updates, and element Drop.
// Mistakes: assigning with `*p = v` into uninitialized memory; forgetting to drop elements before dealloc; off-by-one in insert's copy count;
// not handling capacity 0 (dealloc of a dangling pointer); capacity overflow.
// Follow-ups: ZST support (cap = usize::MAX), `IntoIter` that owns the buffer, `shrink_to_fit`, `Vec<MaybeUninit<T>>` / `RawVec` split, Miri.
// ---------------------------------------------------------------------------------------------------------------------
struct MyVec<T> {
    ptr: NonNull<T>,
    cap: usize,
    len: usize,
    _owns: PhantomData<T>,
}
// SAFETY: MyVec<T> uniquely owns its buffer, exactly like Vec<T>; sending or sharing it is as safe as sending or sharing the T values.
unsafe impl<T: Send> Send for MyVec<T> {}
unsafe impl<T: Sync> Sync for MyVec<T> {}

impl<T> MyVec<T> {
    fn new() -> Self {
        assert!(
            size_of::<T>() != 0,
            "zero-sized types are not supported by this teaching version"
        );
        MyVec {
            ptr: NonNull::dangling(),
            cap: 0,
            len: 0,
            _owns: PhantomData,
        }
    }
    fn capacity(&self) -> usize {
        self.cap
    }
    fn grow(&mut self) {
        let new_cap = if self.cap == 0 {
            4
        } else {
            self.cap.checked_mul(2).expect("capacity overflow")
        };
        let new_layout = Layout::array::<T>(new_cap).expect("capacity overflow"); // errors if the size exceeds isize::MAX
        // SAFETY: new_layout has non-zero size (T is not a ZST and new_cap >= 4). For realloc, `self.ptr` was allocated by this global
        // allocator with exactly `Layout::array::<T>(self.cap)` (same alignment), and the new size is non-zero and checked above.
        let p = unsafe {
            if self.cap == 0 {
                alloc::alloc(new_layout)
            } else {
                alloc::realloc(
                    self.ptr.as_ptr() as *mut u8,
                    Layout::array::<T>(self.cap).unwrap(),
                    new_layout.size(),
                )
            }
        };
        self.ptr = match NonNull::new(p as *mut T) {
            Some(p) => p,
            None => alloc::handle_alloc_error(new_layout),
        };
        self.cap = new_cap;
    }
    fn push(&mut self, v: T) {
        if self.len == self.cap {
            self.grow();
        }
        // SAFETY: len < cap after grow, so slot `len` is inside the allocation and uninitialized: `write` does not drop anything.
        unsafe { ptr::write(self.ptr.as_ptr().add(self.len), v) };
        self.len += 1;
    }
    fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1; // shrink first: the slot is now logically uninitialized, so a panic below cannot double drop
        // SAFETY: slot `len` (the old last element) was initialized and is no longer counted, so we move it out exactly once.
        Some(unsafe { ptr::read(self.ptr.as_ptr().add(self.len)) })
    }
    fn insert(&mut self, i: usize, v: T) {
        assert!(i <= self.len, "insert index out of bounds");
        if self.len == self.cap {
            self.grow();
        }
        // SAFETY: i <= len < cap. We move the `len - i` initialized elements one slot right (ranges overlap, so `copy`, a memmove),
        // which stays inside the allocation, then write into the now-duplicated, logically vacated slot `i` without dropping it.
        unsafe {
            let p = self.ptr.as_ptr().add(i);
            ptr::copy(p, p.add(1), self.len - i);
            ptr::write(p, v);
        }
        self.len += 1;
    }
    fn remove(&mut self, i: usize) -> T {
        assert!(i < self.len, "remove index out of bounds");
        self.len -= 1;
        // SAFETY: i < old len. We move element `i` out, then slide the `len - i` elements after it one slot left; the vacated last slot is
        // beyond the new `len`, so nothing is dropped twice.
        unsafe {
            let p = self.ptr.as_ptr().add(i);
            let v = ptr::read(p);
            ptr::copy(p.add(1), p, self.len - i);
            v
        }
    }
    fn truncate(&mut self, n: usize) {
        if n >= self.len {
            return;
        }
        let tail = self.len - n;
        self.len = n; // set len first: if an element's Drop panics, the rest leaks instead of being dropped twice
        // SAFETY: slots n..n+tail were initialized and are no longer owned by `len`, so dropping them in place happens exactly once.
        unsafe {
            ptr::drop_in_place(ptr::slice_from_raw_parts_mut(
                self.ptr.as_ptr().add(n),
                tail,
            ))
        };
    }
    fn drain(&mut self, range: Range<usize>) -> Drain<'_, T> {
        assert!(
            range.start <= range.end && range.end <= self.len,
            "drain range out of bounds"
        );
        let tail_len = self.len - range.end;
        self.len = range.start; // leak amplification: a leaked Drain leaks the tail but cannot cause UB
        Drain {
            vec: self,
            idx: range.start,
            end: range.end,
            tail_start: range.end,
            tail_len,
        }
    }
}
impl<T> Deref for MyVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        // SAFETY: ptr is non-null and aligned (dangling-but-aligned when len == 0 is allowed for empty slices), and the first `len`
        // slots are initialized; the shared borrow of self prevents mutation for the slice's lifetime.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}
impl<T> DerefMut for MyVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: as in `deref`, and `&mut self` guarantees exclusive access to the buffer.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}
impl<T> Drop for MyVec<T> {
    fn drop(&mut self) {
        // SAFETY: the first `len` slots are initialized and owned by us; drop them once. The buffer (if any) was allocated with
        // `Layout::array::<T>(cap)` by the global allocator in `grow`, and cap == 0 means nothing was allocated.
        unsafe {
            ptr::drop_in_place(ptr::slice_from_raw_parts_mut(self.ptr.as_ptr(), self.len));
            if self.cap != 0 {
                alloc::dealloc(
                    self.ptr.as_ptr() as *mut u8,
                    Layout::array::<T>(self.cap).unwrap(),
                );
            }
        }
    }
}
impl<T> Extend<T> for MyVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, it: I) {
        it.into_iter().for_each(|x| self.push(x));
    }
}
impl<T> FromIterator<T> for MyVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Self {
        let mut v = MyVec::new();
        v.extend(it);
        v
    }
}
struct Drain<'a, T> {
    vec: &'a mut MyVec<T>,
    idx: usize,
    end: usize,
    tail_start: usize,
    tail_len: usize,
}
impl<T> Iterator for Drain<'_, T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        if self.idx == self.end {
            return None;
        }
        // SAFETY: slots idx..end are initialized, no longer counted in vec.len, and each is read at most once because idx advances.
        let v = unsafe { ptr::read(self.vec.ptr.as_ptr().add(self.idx)) };
        self.idx += 1;
        Some(v)
    }
}
impl<T> Drop for Drain<'_, T> {
    fn drop(&mut self) {
        while self.next().is_some() {} // drop the elements the caller did not consume
        let start = self.vec.len;
        // SAFETY: the tail slots tail_start..tail_start+tail_len are initialized; `start <= tail_start`, so we slide them left inside the allocation
        // (overlap possible: memmove) and then the whole prefix of `start + tail_len` slots is initialized again.
        unsafe {
            let p = self.vec.ptr.as_ptr();
            ptr::copy(p.add(self.tail_start), p.add(start), self.tail_len);
        }
        self.vec.len = start + self.tail_len;
    }
}
fn q1() {
    let mut v: MyVec<i32> = MyVec::new();
    assert!(v.is_empty() && v.pop().is_none() && v.capacity() == 0);
    v.extend([1, 2, 3, 4, 5]);
    assert_eq!(&*v, &[1, 2, 3, 4, 5]);
    assert!(v.capacity() >= 5);
    v.insert(0, 0);
    v.insert(6, 6);
    assert_eq!(v.remove(3), 3);
    assert_eq!(v.iter().sum::<i32>(), 1 + 2 + 4 + 5 + 6); // 0, 1, 2, 4, 5, 6 after the edits
    assert_eq!(v.drain(1..3).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(&*v, &[0, 4, 5, 6]);
    v.sort_by(|a, b| b.cmp(a)); // slice methods through DerefMut
    assert_eq!(v[0], 6);
    let strings: MyVec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(strings.join("-"), "a-b-c");

    // 30k random operations against Vec<u32> of ids, with a drop log
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut next_id = 0u32;
    let mut mk = |log: &Rc<RefCell<Vec<u32>>>| {
        next_id += 1;
        D {
            id: next_id - 1,
            log: log.clone(),
        }
    };
    let (mut mine, mut model): (MyVec<D>, Vec<u32>) = (MyVec::new(), Vec::new());
    let mut r = Rng(0x3232_3232_ABAB_0001);
    for step in 0..30_000 {
        match r.range(9) {
            0..=2 => {
                let d = mk(&log);
                model.push(d.id);
                mine.push(d);
            }
            3 => assert_eq!(mine.pop().map(|d| d.id), model.pop()),
            4 => {
                let i = r.range(model.len() + 1);
                let d = mk(&log);
                model.insert(i, d.id);
                mine.insert(i, d);
            }
            5 if !model.is_empty() => {
                let i = r.range(model.len());
                assert_eq!(mine.remove(i).id, model.remove(i));
            }
            6 if !model.is_empty() => {
                let a = r.range(model.len() + 1);
                let b = a + r.range(model.len() - a + 1);
                let take = r.range(b - a + 1);
                let got: Vec<u32> = mine.drain(a..b).take(take).map(|d| d.id).collect(); // the rest of the range is dropped by Drain::drop
                let want: Vec<u32> = model.drain(a..b).take(take).collect();
                assert_eq!(got, want);
            }
            7 => {
                let n = r.range(model.len() + 1);
                mine.truncate(n);
                model.truncate(n);
            }
            _ => {
                mine.reverse();
                model.reverse();
            }
        }
        if model.len() > 150 {
            mine.truncate(50);
            model.truncate(50);
        }
        if step % 7 == 0 {
            assert_eq!(mine.iter().map(|d| d.id).collect::<Vec<_>>(), model);
        }
        assert!(mine.capacity() >= mine.len());
    }
    assert_eq!(mine.iter().map(|d| d.id).collect::<Vec<_>>(), model);
    drop(mine);
    assert_each_dropped_once(&log, next_id);
}

fn main() {
    q1();
    println!("Q1: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_starts_at_zero_then_four_then_doubles() {
        let mut v = MyVec::new();
        assert_eq!(v.capacity(), 0);
        let mut seen = Vec::new();
        for i in 0..9 {
            v.push(i);
            seen.push(v.capacity());
        }
        assert_eq!(seen, [4, 4, 4, 4, 8, 8, 8, 8, 16]);
    }

    #[test]
    fn a_leaked_drain_leaks_the_tail_but_never_drops_twice() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut v: MyVec<D> = (0..5)
            .map(|id| D {
                id,
                log: log.clone(),
            })
            .collect();
        std::mem::forget(v.drain(1..3)); // the header's "leak amplification": len drops to the range start
        assert_eq!(v.len(), 1);
        drop(v);
        assert_eq!(
            *log.borrow(),
            [0],
            "only the kept prefix is dropped, each element at most once"
        );
    }

    #[test]
    #[should_panic(expected = "insert index out of bounds")]
    fn insert_past_the_end_panics() {
        let mut v = MyVec::new();
        v.push(1);
        v.insert(2, 9);
    }
}
