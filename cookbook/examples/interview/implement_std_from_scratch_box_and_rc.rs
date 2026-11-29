//! RECIPE 5250 (interview): "implement it yourself" Rust questions: `MyBox<T>`, and a single-threaded `MyRc<T>`/`MyWeak<T>` with strong and weak counts and upgrade.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_box_and_rc
//! COMMON USES: smart pointers, Deref coercion, reference counting, breaking cycles with Weak (parent pointers, observer lists).
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 2 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch.rs (Q1). Next: implement_std_from_scratch_stacks_and_queues.rs (Q4-Q5).
//!
//! QUESTION BANK
//! Q2. Implement `MyBox<T>`: heap allocation, Deref/DerefMut, Drop, and why `*b` can move out of a real Box. [Medium] [asked: very common]
//! Q3. Implement a single-threaded `MyRc<T>` and `MyWeak<T>` with strong/weak counts and upgrade. [Hard] [asked: very common]

use std::alloc::{self, Layout};
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::mem::{self, ManuallyDrop, size_of};
use std::ops::{Deref, DerefMut};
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
// Q2. Implement `MyBox<T>`.
// A Box is a uniquely owning pointer to one heap value: allocate with `Layout::new::<T>()`, `ptr::write` the value, `Deref`/`DerefMut` hand out
// references, `Drop` runs the destructor (`drop_in_place`) and frees. Zero-sized T allocates nothing (dangling pointer). Deref is what makes
// `&MyBox<String>` coerce to `&str` and what lets `b.len()` auto-deref.
// Rust wrinkle: the built-in `Box` is magic: `*b` can MOVE the value out (`let x = *b;`) because the compiler knows Box's ownership. For a
// user type, `*mb` always yields a place behind `Deref`, so moving out is an error; provide `into_inner(self)` instead (read, free, `mem::forget`).
// Interviewer is testing: Deref vs DerefMut, deref coercion, Drop ordering, and knowing why Box is special-cased.
// Mistakes: freeing without dropping the value (leaks its resources); dropping then reading in `into_inner` (use-after-drop); forgetting
// `mem::forget(self)` so Drop runs a second time (double free).
// Follow-ups: `Box<dyn Trait>` (needs unsized coercion: `CoerceUnsized`, unstable, so std only), `Box::leak`, `Pin<Box<T>>`.
// ---------------------------------------------------------------------------------------------------------------------
struct MyBox<T> {
    ptr: NonNull<T>,
    _owns: PhantomData<T>,
}
impl<T> MyBox<T> {
    fn new(x: T) -> Self {
        let ptr = if size_of::<T>() == 0 {
            NonNull::dangling()
        } else {
            let layout = Layout::new::<T>();
            // SAFETY: the layout has non-zero size here (ZST handled above).
            let p = unsafe { alloc::alloc(layout) } as *mut T;
            NonNull::new(p).unwrap_or_else(|| alloc::handle_alloc_error(layout))
        };
        // SAFETY: `ptr` is valid for writes of one T (fresh allocation, or dangling for a ZST where writes are no-ops) and holds no value yet.
        unsafe { ptr.as_ptr().write(x) };
        MyBox {
            ptr,
            _owns: PhantomData,
        }
    }
    fn into_inner(self) -> T {
        // SAFETY: the pointee is initialized; we move it out once, free the memory it lived in, and `forget(self)` stops Drop from running again.
        let v = unsafe { self.ptr.as_ptr().read() };
        if size_of::<T>() != 0 {
            unsafe { alloc::dealloc(self.ptr.as_ptr() as *mut u8, Layout::new::<T>()) };
        }
        mem::forget(self);
        v
    }
}
impl<T> Deref for MyBox<T> {
    type Target = T;
    // SAFETY (both derefs): the pointer is valid and aligned for the whole life of the MyBox and points at an initialized T; `&self` / `&mut self`
    // give the matching shared / exclusive access.
    fn deref(&self) -> &T {
        unsafe { self.ptr.as_ref() }
    }
}
impl<T> DerefMut for MyBox<T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { self.ptr.as_mut() }
    }
}
impl<T> Drop for MyBox<T> {
    fn drop(&mut self) {
        // SAFETY: the value is initialized and owned; drop it once, then free the allocation made in `new` with the same layout (none for ZSTs).
        unsafe {
            ptr::drop_in_place(self.ptr.as_ptr());
            if size_of::<T>() != 0 {
                alloc::dealloc(self.ptr.as_ptr() as *mut u8, Layout::new::<T>());
            }
        }
    }
}
fn q2() {
    let mut b = MyBox::new(String::from("hello"));
    b.push_str(" world"); // DerefMut + auto-deref method call
    assert_eq!(b.len(), 11);
    fn takes_str(s: &str) -> usize {
        s.len()
    }
    assert_eq!(takes_str(&b), 11); // &MyBox<String> -> &String -> &str (two deref coercions)
    assert_eq!(b.into_inner(), "hello world");
    let z = MyBox::new(()); // zero-sized: no allocation at all
    assert_eq!(*z, ());
    let log = Rc::new(RefCell::new(Vec::new()));
    let a = MyBox::new(D {
        id: 0,
        log: log.clone(),
    });
    let c = MyBox::new(D {
        id: 1,
        log: log.clone(),
    });
    let inner = c.into_inner(); // moved out, not dropped yet
    assert!(log.borrow().is_empty());
    drop(a);
    assert_eq!(*log.borrow(), vec![0]);
    drop(inner);
    assert_each_dropped_once(&log, 2);
    let big = MyBox::new([7u64; 1000]);
    assert_eq!(big.iter().sum::<u64>(), 7000);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. Implement a single-threaded `MyRc<T>` and `MyWeak<T>`.
// One heap block `RcBox { strong, weak, value }` shared by all handles. `clone` bumps `strong`; dropping the LAST strong handle drops the value
// (even while Weak handles keep the block alive); the block itself is freed when `weak` reaches 0. Std's trick, copied here: all strong handles
// together hold ONE implicit weak count, so `weak` reaching 0 means "no strong and no explicit weak". `Weak::upgrade` returns Some only while
// strong > 0, and increments it. Counts are `Cell<usize>` because they mutate through `&self`.
// Rust wrinkle: the value is `ManuallyDrop<T>` so freeing the block (a `Box::from_raw`) does not drop it a second time; the value is dropped
// explicitly when strong hits 0. `NonNull<RcBox<T>>` makes the handles `!Send`/`!Sync` automatically (correct: the counts are not atomic).
// Interviewer is testing: the two-counter protocol and its ordering, why cycles leak, Weak for parent pointers, and why Rc is not Send.
// Mistakes: freeing the block at strong == 0 while a Weak still points at it (use-after-free); not holding the implicit weak (double free);
// `upgrade` that resurrects at strong == 0.
// Follow-ups: `Rc::make_mut` (clone-on-write), `Arc` (atomic counts, Release decrement + Acquire fence), `Rc<[T]>`/`Rc<str>` (unsized).
// ---------------------------------------------------------------------------------------------------------------------
struct RcBox<T> {
    strong: Cell<usize>,
    weak: Cell<usize>, // number of Weak handles + 1 while any strong handle exists
    value: ManuallyDrop<T>,
}
struct MyRc<T> {
    ptr: NonNull<RcBox<T>>,
    _owns: PhantomData<RcBox<T>>,
}
struct MyWeak<T> {
    ptr: NonNull<RcBox<T>>,
}
impl<T> MyRc<T> {
    fn new(v: T) -> Self {
        let b = Box::new(RcBox {
            strong: Cell::new(1),
            weak: Cell::new(1),
            value: ManuallyDrop::new(v),
        });
        MyRc {
            ptr: NonNull::from(Box::leak(b)),
            _owns: PhantomData,
        }
    }
    fn inner(&self) -> &RcBox<T> {
        // SAFETY: the block stays allocated while any strong handle exists (strong >= 1 implies weak >= 1), and we hold a strong handle.
        unsafe { self.ptr.as_ref() }
    }
    fn strong_count(this: &Self) -> usize {
        this.inner().strong.get()
    }
    fn weak_count(this: &Self) -> usize {
        this.inner().weak.get() - 1
    }
    fn ptr_eq(a: &Self, b: &Self) -> bool {
        a.ptr == b.ptr
    }
    fn downgrade(this: &Self) -> MyWeak<T> {
        this.inner().weak.set(this.inner().weak.get() + 1);
        MyWeak { ptr: this.ptr }
    }
    fn get_mut(this: &mut Self) -> Option<&mut T> {
        if this.inner().strong.get() == 1 && this.inner().weak.get() == 1 {
            // SAFETY: we are the only strong handle and no Weak exists, so nobody else can reach the value: exclusive access is real.
            Some(unsafe { &mut *(*this.ptr.as_ptr()).value })
        } else {
            None
        }
    }
}
impl<T> Clone for MyRc<T> {
    fn clone(&self) -> Self {
        self.inner().strong.set(self.inner().strong.get() + 1);
        MyRc {
            ptr: self.ptr,
            _owns: PhantomData,
        }
    }
}
impl<T> Deref for MyRc<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.inner().value
    }
}
impl<T> Drop for MyRc<T> {
    fn drop(&mut self) {
        let s = self.inner().strong.get() - 1;
        self.inner().strong.set(s);
        if s == 0 {
            // SAFETY: strong just reached 0, so no other strong handle exists and the value is initialized: drop it exactly once. Weak handles
            // never touch `value` (upgrade checks strong first), so the drop cannot race with a reader.
            unsafe { ManuallyDrop::drop(&mut (*self.ptr.as_ptr()).value) };
            let w = self.inner().weak.get() - 1; // release the implicit weak shared by all strong handles
            self.inner().weak.set(w);
            if w == 0 {
                // SAFETY: no strong and no weak handles remain; the block came from `Box::leak`, and ManuallyDrop prevents a second value drop.
                unsafe { drop(Box::from_raw(self.ptr.as_ptr())) };
            }
        }
    }
}
impl<T> MyWeak<T> {
    fn upgrade(&self) -> Option<MyRc<T>> {
        // SAFETY: the block is alive while any Weak exists (weak count >= 1 for us), so reading the counters is valid.
        let b = unsafe { self.ptr.as_ref() };
        if b.strong.get() == 0 {
            return None;
        }
        b.strong.set(b.strong.get() + 1);
        Some(MyRc {
            ptr: self.ptr,
            _owns: PhantomData,
        })
    }
}
impl<T> Clone for MyWeak<T> {
    fn clone(&self) -> Self {
        // SAFETY: as in `upgrade`.
        let b = unsafe { self.ptr.as_ref() };
        b.weak.set(b.weak.get() + 1);
        MyWeak { ptr: self.ptr }
    }
}
impl<T> Drop for MyWeak<T> {
    fn drop(&mut self) {
        // SAFETY: our own weak count keeps the block allocated until we decrement it below.
        let b = unsafe { self.ptr.as_ref() };
        let w = b.weak.get() - 1;
        b.weak.set(w);
        if w == 0 {
            // SAFETY: last handle of any kind: free the block (the value, if it was ever alive, was already dropped when strong hit 0).
            unsafe { drop(Box::from_raw(self.ptr.as_ptr())) };
        }
    }
}
fn q3() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let a = MyRc::new(D {
        id: 0,
        log: log.clone(),
    });
    let b = a.clone();
    let w = MyRc::downgrade(&a);
    assert_eq!((MyRc::strong_count(&a), MyRc::weak_count(&a)), (2, 1));
    assert!(MyRc::ptr_eq(&a, &b) && a.id == 0);
    drop(a);
    assert!(w.upgrade().is_some() && log.borrow().is_empty());
    drop(b); // last strong handle: value dropped NOW even though `w` is alive
    assert_eq!(*log.borrow(), vec![0]);
    assert!(w.upgrade().is_none());
    drop(w); // block freed (checked by Miri/ASan; here by not crashing)
    let mut solo = MyRc::new(5);
    *MyRc::get_mut(&mut solo).unwrap() += 1;
    let other = solo.clone();
    assert!(MyRc::get_mut(&mut solo).is_none());
    assert_eq!(*other, 6);
    // parent <-> child with a Weak back pointer: no cycle, everything is dropped
    struct Node {
        d: D,
        parent: RefCell<Option<MyWeak<Node>>>,
        kids: RefCell<Vec<MyRc<Node>>>,
    }
    let log2 = Rc::new(RefCell::new(Vec::new()));
    let mk = |id| {
        MyRc::new(Node {
            d: D {
                id,
                log: log2.clone(),
            },
            parent: RefCell::new(None),
            kids: RefCell::new(vec![]),
        })
    };
    let root = mk(0);
    for id in 1..=3 {
        let kid = mk(id);
        *kid.parent.borrow_mut() = Some(MyRc::downgrade(&root));
        root.kids.borrow_mut().push(kid);
    }
    let kid = root.kids.borrow()[1].clone();
    assert_eq!(
        kid.parent
            .borrow()
            .as_ref()
            .unwrap()
            .upgrade()
            .unwrap()
            .d
            .id,
        0
    );
    drop(root);
    assert_eq!(
        log2.borrow().len(),
        3,
        "root and two other kids are gone; `kid` is still held"
    );
    assert!(
        kid.parent.borrow().as_ref().unwrap().upgrade().is_none(),
        "the parent is dead"
    );
    drop(kid);
    assert_each_dropped_once(&log2, 4);
    // randomized: many handles cloned and dropped in random order, value dropped exactly once
    let mut r = Rng(0x0303_C0DE_0303_0303);
    for _ in 0..2000 {
        let log = Rc::new(RefCell::new(Vec::new()));
        let first = MyRc::new(D {
            id: 0,
            log: log.clone(),
        });
        let (mut strongs, mut weaks) = (vec![first], Vec::new());
        for _ in 0..20 {
            match r.range(4) {
                0 => {
                    let c = strongs[r.range(strongs.len().max(1)) % strongs.len().max(1)..]
                        .first()
                        .cloned();
                    if let Some(c) = c {
                        strongs.push(c.clone());
                    } else if let Some(w) = weaks.last().and_then(|w: &MyWeak<D>| w.upgrade()) {
                        strongs.push(w);
                    }
                }
                1 => {
                    if let Some(s) = strongs.first() {
                        weaks.push(MyRc::downgrade(s));
                    } else if let Some(w) = weaks.first() {
                        weaks.push(w.clone());
                    }
                }
                2 => {
                    if !strongs.is_empty() {
                        let i = r.range(strongs.len());
                        strongs.swap_remove(i);
                    }
                }
                _ => {
                    if !weaks.is_empty() {
                        let i = r.range(weaks.len());
                        weaks.swap_remove(i);
                    }
                }
            }
            assert_eq!(log.borrow().len(), if strongs.is_empty() { 1 } else { 0 });
            if let Some(s) = strongs.first() {
                assert_eq!(MyRc::strong_count(s), strongs.len());
                assert_eq!(MyRc::weak_count(s), weaks.len());
            }
        }
        drop(strongs);
        drop(weaks);
        assert_eq!(*log.borrow(), vec![0]);
    }
}

fn main() {
    q2();
    println!("Q2: ok");
    q3();
    println!("Q3: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deref_coercion_lets_a_mybox_string_pass_as_str() {
        fn chars(s: &str) -> usize {
            s.chars().count()
        }
        let mut b = MyBox::new(String::from("héllo"));
        assert_eq!(chars(&b), 5); // &MyBox<String> -> &String -> &str
        b.push('!'); // DerefMut
        assert_eq!(b.into_inner(), "héllo!");
    }

    #[test]
    fn weak_upgrade_fails_once_the_last_strong_handle_is_gone() {
        let a = MyRc::new(7);
        let w = MyRc::downgrade(&a);
        let b = w.upgrade().expect("a strong handle is alive");
        assert_eq!((MyRc::strong_count(&a), MyRc::weak_count(&a)), (2, 1));
        assert!(MyRc::ptr_eq(&a, &b));
        drop(a);
        drop(b);
        assert!(w.upgrade().is_none());
    }

    #[test]
    fn get_mut_is_refused_while_the_value_is_shared() {
        let mut a = MyRc::new(1);
        let w = MyRc::downgrade(&a);
        assert!(
            MyRc::get_mut(&mut a).is_none(),
            "a Weak could upgrade and read it"
        );
        drop(w);
        *MyRc::get_mut(&mut a).unwrap() += 1;
        assert_eq!(*a, 2);
    }
}
