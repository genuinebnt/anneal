//! RECIPE 5254 (interview): "implement it yourself" Rust questions: a spinlock `MyMutex<T>` with an RAII guard and the right memory orderings, and a `thread::scope`-like helper.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_spinlock_and_scope
//! COMMON USES: lock primitives, Acquire/Release pairs, RAII guards, threads that borrow from the stack.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 6 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_iterators_and_option.rs (Q8-Q9). Next: implement_std_from_scratch_cow_and_errors.rs (Q12-Q13).
//!
//! QUESTION BANK
//! Q10. Implement a spinlock `MyMutex<T>` with an RAII guard and the right memory orderings. [Hard] [asked: common]
//! Q11. Implement a `thread::scope`-like helper that lets threads borrow from the stack. [Hard] [asked: occasional]

use std::cell::{RefCell, UnsafeCell};
use std::marker::PhantomData;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Implement a spinlock `MyMutex<T>` with an RAII guard.
// State: `AtomicBool locked` plus `UnsafeCell<T>` (the ONLY legal way to mutate through a shared reference). `lock` loops on
// `compare_exchange_weak(false, true, Acquire, Relaxed)`; success means we own the lock. The guard derefs to the data and its Drop does
// `store(false, Release)`. Orderings: ACQUIRE on lock + RELEASE on unlock make everything written by the previous holder visible to the next:
// that pair is the whole happens-before edge. The failure ordering can be Relaxed. Spin on a plain `load` (test-and-test-and-set) to avoid
// hammering the cache line with writes, and `spin_loop()` hints the CPU.
// Rust wrinkle: `unsafe impl<T: Send> Sync for MyMutex<T>`: sharing the lock across threads hands `&mut T` to one thread at a time, so T needs only
// `Send`, not `Sync`. The guard is `!Send` (a PhantomData of a raw pointer) so it cannot be unlocked from another thread. No poisoning here.
// Interviewer is testing: the Acquire/Release pairing, why `UnsafeCell`, the Sync bound reasoning, and why spinlocks are for SHORT critical sections
// (use `std::sync::Mutex` or `parking_lot` otherwise: they park the thread instead of burning CPU).
// Mistakes: `Relaxed` on both ends (data race on the protected value); `SeqCst` everywhere without understanding; guard that implements Send.
// Follow-ups: ticket lock for fairness; futex-based mutex (std's implementation); `try_lock`; poisoning on panic; loom testing.
// ---------------------------------------------------------------------------------------------------------------------
struct MyMutex<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}
// SAFETY: the lock serializes all access to `data`: at most one guard (hence one &mut T) exists at a time, so sharing &MyMutex<T> across threads is
// like moving the T between threads one at a time, which only requires T: Send.
unsafe impl<T: Send> Sync for MyMutex<T> {}
unsafe impl<T: Send> Send for MyMutex<T> {}
struct MyGuard<'a, T> {
    lock: &'a MyMutex<T>,
    _not_send: PhantomData<*mut ()>,
}
impl<T> MyMutex<T> {
    fn new(v: T) -> Self {
        MyMutex {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(v),
        }
    }
    fn lock(&self) -> MyGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                std::hint::spin_loop();
            }
        }
        MyGuard {
            lock: self,
            _not_send: PhantomData,
        }
    }
    fn try_lock(&self) -> Option<MyGuard<'_, T>> {
        self.locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| MyGuard {
                lock: self,
                _not_send: PhantomData,
            })
    }
    fn into_inner(self) -> T {
        self.data.into_inner()
    }
}
impl<T> Deref for MyGuard<'_, T> {
    type Target = T;
    // SAFETY (deref and deref_mut): a live guard means this thread holds the lock, so no other reference to the data exists; `&mut self` makes
    // the exclusive borrow of the guard match the exclusive borrow of the data.
    fn deref(&self) -> &T {
        unsafe { &*self.lock.data.get() }
    }
}
impl<T> DerefMut for MyGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.data.get() }
    }
}
impl<T> Drop for MyGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
    }
}
fn q10() {
    let m = MyMutex::new(0u64);
    {
        let mut g = m.lock();
        *g += 5;
        assert!(m.try_lock().is_none(), "locked: try_lock must fail");
    }
    assert_eq!(*m.try_lock().unwrap(), 5);
    // 8 threads x 5000 increments plus pushes into a shared Vec: no lost updates
    let shared = MyMutex::new((0u64, Vec::<usize>::new()));
    thread::scope(|s| {
        for t in 0..8 {
            let shared = &shared;
            s.spawn(move || {
                for i in 0..5000 {
                    let mut g = shared.lock();
                    g.0 += 1;
                    if i % 1000 == 0 {
                        g.1.push(t);
                    }
                }
            });
        }
    });
    let (count, pushes) = shared.into_inner();
    assert_eq!(count, 40_000);
    assert_eq!(pushes.len(), 8 * 5);
    let mut per_thread = [0; 8];
    pushes.iter().for_each(|&t| per_thread[t] += 1);
    assert_eq!(per_thread, [5; 8]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Implement a `thread::scope`-like helper.
// Plain `thread::spawn` demands `'static` closures because the new thread may outlive the caller. A SCOPE fixes that by guaranteeing every thread it
// spawned is JOINED before the scope function returns, so borrowing stack data is sound. Implementation: `my_scope(|s| { s.spawn(...) })` runs the
// user closure, then joins all handles (also when the closure panics, via `catch_unwind`), and re-panics if any thread panicked. `spawn` has to erase
// the `'env` lifetime to hand the closure to `thread::spawn`: a `transmute` to `'static`. That transmute is the ONE unsafe step, sound only because of
// the join guarantee.
// Rust wrinkle: `'env` is a lifetime PARAMETER of `my_scope`, so it outlives the call; borrowed locals created inside the user closure are shorter and
// cannot be captured, which blocks use-after-free. The `PhantomData<&'env mut &'env ()>` makes `'env` invariant (std does the same); MyScope holds a
// `RefCell` so it is `!Sync`: a spawned closure cannot capture `&MyScope` and spawn grandchildren (std supports that with atomics: out of scope here).
// Interviewer is testing: why `spawn` needs `'static` normally, the join-before-return argument, panic propagation, and where unsafe is unavoidable.
// Mistakes: not joining on the panic path (use-after-free of stack data); forgetting to propagate a child panic; making the handle list shared across threads.
// Follow-ups: return values from scoped threads (a `ScopedJoinHandle<T>`), nested spawns, rayon's `scope`, crossbeam's scope (the original).
// ---------------------------------------------------------------------------------------------------------------------
struct MyScope<'env> {
    handles: RefCell<Vec<JoinHandle<()>>>,
    _env: PhantomData<&'env mut &'env ()>,
}
impl<'env> MyScope<'env> {
    fn spawn<F: FnOnce() + Send + 'env>(&self, f: F) {
        let boxed: Box<dyn FnOnce() + Send + 'env> = Box::new(f);
        // SAFETY: we only erase the lifetime. `my_scope` joins every handle recorded here before it returns (on both the normal and the panic path),
        // so the closure, and everything it borrows for 'env, cannot be used after those borrows end.
        let boxed: Box<dyn FnOnce() + Send + 'static> = unsafe { mem::transmute(boxed) };
        self.handles.borrow_mut().push(thread::spawn(boxed));
    }
}
fn my_scope<'env, F, R>(f: F) -> R
where
    F: FnOnce(&MyScope<'env>) -> R,
{
    let scope = MyScope {
        handles: RefCell::new(Vec::new()),
        _env: PhantomData,
    };
    let result = panic::catch_unwind(AssertUnwindSafe(|| f(&scope)));
    let mut child_panicked = false;
    for h in scope.handles.take() {
        child_panicked |= h.join().is_err(); // join EVERY thread before anything is allowed to return or unwind
    }
    match result {
        Err(p) => panic::resume_unwind(p),
        Ok(_) if child_panicked => panic!("a scoped thread panicked"),
        Ok(r) => r,
    }
}
fn q11() {
    let mut data: Vec<u64> = (0..1000).collect();
    let weights = vec![3u64; 10];
    let total = AtomicUsize::new(0);
    my_scope(|s| {
        for (i, chunk) in data.chunks_mut(100).enumerate() {
            let (weights, total) = (&weights, &total); // borrowed from the stack: impossible with thread::spawn
            s.spawn(move || {
                for x in chunk.iter_mut() {
                    *x = *x * *x + weights[i];
                }
                total.fetch_add(chunk.len(), Ordering::Relaxed);
            });
        }
    });
    assert_eq!(total.load(Ordering::Relaxed), 1000);
    assert!(
        data.iter()
            .enumerate()
            .all(|(i, &x)| x == (i * i) as u64 + 3)
    );
    // a panicking child: the scope still joins the other thread, then panics
    let finished = AtomicBool::new(false);
    let old_hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {})); // silence the expected panic message
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        my_scope(|s| {
            s.spawn(|| panic!("boom"));
            s.spawn(|| {
                thread::sleep(std::time::Duration::from_millis(20));
                finished.store(true, Ordering::SeqCst);
            });
        })
    }));
    panic::set_hook(old_hook);
    assert!(outcome.is_err(), "child panic must propagate");
    assert!(
        finished.load(Ordering::SeqCst),
        "the sibling thread was joined before the panic left the scope"
    );
    // returns the closure's value
    assert_eq!(my_scope(|_| 42), 42);
}

fn main() {
    q10();
    println!("Q10: ok");
    q11();
    println!("Q11: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_lock_fails_while_a_guard_is_alive() {
        let m = MyMutex::new(1);
        let g = m.lock();
        assert!(m.try_lock().is_none());
        drop(g); // the guard's Drop releases the lock
        *m.try_lock().expect("free again") += 1;
        assert_eq!(m.into_inner(), 2);
    }

    #[test]
    fn scoped_threads_borrow_the_callers_stack() {
        let words = vec!["a", "bb", "ccc"];
        let total = MyMutex::new(0);
        let r = my_scope(|s| {
            for w in &words {
                let total = &total;
                s.spawn(move || *total.lock() += w.len());
            }
            "done"
        });
        assert_eq!((r, total.into_inner()), ("done", 6)); // every thread was joined before my_scope returned
    }
}
