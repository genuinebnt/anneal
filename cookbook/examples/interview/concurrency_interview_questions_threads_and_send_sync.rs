//! RECIPE 5264 (interview): concurrency interview questions: async tasks vs OS threads, how to cancel a running thread, and which types are Send and Sync.
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_threads_and_send_sync
//! COMMON USES: choosing threads or async, cooperative cancellation tokens, reading the compiler's Send and Sync errors.
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 6 of 7 of the concurrency questions. Before: concurrency_interview_questions_atomics.rs (Q15-Q17). Next: concurrency_interview_questions_wakeups_and_singleflight.rs (Q21-Q22).
//!
//! QUESTION BANK
//! Q18. Async tasks vs OS threads: what actually differs? [Medium] [asked: very common]
//! Q19. How do you cancel a running thread? [Medium] [asked: very common]
//! Q20. Send and Sync: reason about which types are which, and why the compiler rejects the rest. [Hard] [asked: very common]

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Q18. async tasks vs OS threads
// ---------------------------------------------------------------------------
/// ANSWER: an OS thread = a kernel-scheduled stack (virtual 2 MiB default in Rust, ~10-20 us to create, context switches in the kernel).
/// An async task = a heap-allocated state machine (hundreds of bytes) multiplexed by an executor over a FEW worker threads; waiting costs no thread.
/// So: 100k concurrent idle connections are fine as tasks, impossible as threads. But a task that BLOCKS (CPU loop, `thread::sleep`, blocking
/// IO) freezes its worker and every task queued behind it. CPU-bound work wants threads/rayon (`spawn_blocking` from async).
///
/// REALLY TESTING: the cost model, and the blocking-the-executor trap.
/// WRONG: "async is faster" (it is about scalability of waiting, not CPU speed); calling blocking APIs in `async fn`.
/// FOLLOW-UP: how many threads does tokio use by default? One worker per core (+ a blocking pool up to 512).
fn q18_async_vs_threads() {
    use tokio::runtime::Builder;
    let rt = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_time()
        .build()
        .unwrap();
    let ids = Arc::new(Mutex::new(HashSet::new()));
    rt.block_on(async {
        let hs: Vec<_> = (0..5000)
            .map(|_| {
                let ids = ids.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    ids.lock().unwrap().insert(thread::current().id());
                })
            })
            .collect();
        for h in hs {
            h.await.unwrap();
        }
    });
    assert!(
        ids.lock().unwrap().len() <= 2,
        "5000 tasks ran on at most 2 worker threads"
    );
    let tids = Arc::new(Mutex::new(HashSet::new()));
    let hs: Vec<_> = (0..200)
        .map(|_| {
            let tids = tids.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(1));
                tids.lock().unwrap().insert(thread::current().id());
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(
        tids.lock().unwrap().len(),
        200,
        "200 tasks as threads = 200 OS threads"
    );
    // blocking inside async stalls the whole (single-threaded) executor
    let rt = Builder::new_current_thread().enable_time().build().unwrap();
    let elapsed = rt.block_on(async {
        let t0 = Instant::now();
        let blocker = tokio::spawn(async {
            thread::sleep(Duration::from_millis(40)); // BAD: blocks the only worker
        });
        let quick = tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            Instant::now()
        });
        let done = quick.await.unwrap();
        blocker.await.unwrap();
        done.duration_since(t0)
    });
    assert!(
        elapsed >= Duration::from_millis(35),
        "a 1 ms timer finished only after the blocking task released the worker ({elapsed:?})"
    );
}

// ---------------------------------------------------------------------------
// Q19. cancellation
// ---------------------------------------------------------------------------
/// ANSWER: Rust cannot (safely) kill a thread: no `pthread_cancel`, it would skip destructors and leave locks held. Cancellation is
/// COOPERATIVE: share a token (`AtomicBool` for polling loops; a `Mutex<bool>` + `Condvar` so SLEEPING workers wake immediately), check it at
/// loop heads/between chunks, and make blocking calls interruptible (`recv_timeout`, `wait_timeout`, closing the channel, shutting down the socket).
/// Make cancellation structured: a guard that cancels on Drop so a scope exit stops its children (it asks; join to know they stopped). Async is
/// similar: a dropped future stops at the `.await` where it is suspended, so state must be consistent at every await point (see
/// `structured_concurrency_cancellation`).
///
/// REALLY TESTING: do you know there is no kill, and how to make blocked threads interruptible?
/// WRONG: `AtomicBool` flag + `thread::sleep(10s)` (the flag is not seen for 10 s).
/// FOLLOW-UP: what if the worker is stuck in a blocking syscall? Signal it, or close the fd from another thread.
#[derive(Clone)]
struct CancelToken(Arc<(Mutex<bool>, Condvar)>);
impl CancelToken {
    fn new() -> Self {
        CancelToken(Arc::new((Mutex::new(false), Condvar::new())))
    }
    fn cancel(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
    fn is_cancelled(&self) -> bool {
        *self.0.0.lock().unwrap()
    }
    /// Sleep up to `d`, returning early (true) if cancelled.
    fn sleep(&self, d: Duration) -> bool {
        let (g, _) = self
            .0
            .1
            .wait_timeout_while(self.0.0.lock().unwrap(), d, |c| !*c)
            .unwrap();
        *g
    }
}
struct CancelOnDrop(CancelToken);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
fn q19_cancellation() {
    let tok = CancelToken::new();
    let t = {
        let tok = tok.clone();
        thread::spawn(move || {
            let mut chunks = 0;
            while !tok.sleep(Duration::from_secs(10)) {
                chunks += 1; // would run every 10 s; we cancel long before
            }
            chunks
        })
    };
    let t0 = Instant::now();
    thread::sleep(Duration::from_millis(20));
    tok.cancel();
    assert_eq!(t.join().unwrap(), 0);
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "a condvar-based sleep wakes at once; an AtomicBool + sleep(10s) would not"
    );
    // scope-exit cancels children
    let tok = CancelToken::new();
    let (running_tx, running_rx) = mpsc::channel();
    let h = {
        let tok = tok.clone();
        thread::spawn(move || {
            let mut n = 0u64;
            while !tok.is_cancelled() {
                n += 1;
                if n == 1 {
                    running_tx.send(()).unwrap();
                }
                thread::yield_now();
            }
            n
        })
    };
    {
        let _guard = CancelOnDrop(tok.clone());
        running_rx.recv().unwrap(); // the child has done some work, however late it was scheduled
    } // guard dropped here
    assert!(h.join().unwrap() > 0 && tok.is_cancelled());
}

// ---------------------------------------------------------------------------
// Q20. Send / Sync
// ---------------------------------------------------------------------------
/// ANSWER: `T: Send` = ownership of a T may move to another thread. `T: Sync` = `&T` may be shared across threads (`T: Sync <=> &T: Send`).
/// Both are AUTO traits derived from fields; raw pointers, `Rc` and `Cell`-family types opt out; `unsafe impl` is a promise YOU audit.
/// Table (verified below): `Rc<T>` neither; `Cell/RefCell<T>`: Send (if T) but NOT Sync (unsynchronised interior mutability);
/// `Mutex<T>`: Send+Sync if `T: Send` (the lock restores safety); `MutexGuard`: NOT Send (some OS locks must be released by the locking thread)
/// but Sync; `Arc<T>`: Send+Sync only if `T: Send + Sync` (so `Arc<RefCell<T>>` is NOT Send: the classic error); `*const T`: neither.
/// The compiler errors you see are E0277: "`Rc<..>` cannot be sent between threads safely" when the closure given to `thread::spawn` captures such a type:
///
///     // does NOT compile:
///     let rc = std::rc::Rc::new(1);
///     std::thread::spawn(move || println!("{rc}"));   // E0277: Rc<i32> is not Send
///     // fix: Arc, or move plain data in
///     // does NOT compile:
///     let c = std::sync::Arc::new(std::cell::RefCell::new(1));
///     std::thread::spawn(move || *c.borrow_mut() += 1); // E0277: RefCell<i32> is not Sync, so Arc<RefCell<..>> is not Send
///     // fix: Arc<Mutex<..>>
///
/// REALLY TESTING: derive the answers from the two rules instead of memorising.
/// WRONG: "Mutex makes anything Send" (`Mutex<Rc<T>>` is still not Send); "Sync means thread-safe to mutate".
/// FOLLOW-UP: write a wrapper around a raw pointer and justify `unsafe impl Send`: show the invariant (unique ownership) in a SAFETY comment.
struct P<T: ?Sized>(PhantomData<T>);
trait Fallback {
    fn send(&self) -> bool {
        false
    }
    fn sync(&self) -> bool {
        false
    }
}
impl<T: ?Sized> Fallback for P<T> {}
impl<T: ?Sized + Send> P<T> {
    fn send(&self) -> bool {
        true
    }
}
impl<T: ?Sized + Sync> P<T> {
    fn sync(&self) -> bool {
        true
    }
}
macro_rules! is_send {
    ($t:ty) => {
        P::<$t>(PhantomData).send()
    };
}
macro_rules! is_sync {
    ($t:ty) => {
        P::<$t>(PhantomData).sync()
    };
}
struct RawBox(*mut u8);
// SAFETY (demonstration): RawBox uniquely owns its pointee and exposes no aliasing, so moving it between threads is sound.
unsafe impl Send for RawBox {}
fn q20_send_sync() {
    assert!(is_send!(i32) && is_sync!(i32));
    assert!(!is_send!(Rc<i32>) && !is_sync!(Rc<i32>));
    assert!(is_send!(Cell<i32>) && !is_sync!(Cell<i32>));
    assert!(is_send!(RefCell<i32>) && !is_sync!(RefCell<i32>));
    assert!(
        is_send!(Mutex<Cell<i32>>) && is_sync!(Mutex<Cell<i32>>),
        "Mutex<T> is Sync if T: Send"
    );
    assert!(
        !is_send!(Mutex<Rc<i32>>),
        "a Mutex does not launder a non-Send payload"
    );
    assert!(is_send!(Arc<Mutex<i32>>) && is_sync!(Arc<Mutex<i32>>));
    assert!(
        !is_send!(Arc<RefCell<i32>>),
        "Arc<T> is Send only if T: Send + Sync"
    );
    assert!(!is_send!(MutexGuard<'static, i32>) && is_sync!(MutexGuard<'static, i32>));
    assert!(!is_send!(*const u8) && !is_sync!(*const u8));
    assert!(
        is_send!(RawBox) && !is_sync!(RawBox),
        "unsafe impl Send only; Sync stays off"
    );
    assert!(!is_send!(&Cell<i32>), "&T is Send iff T: Sync");
    assert!(is_send!(&Mutex<i32>));
    assert!(is_send!(AtomicU64) && is_sync!(AtomicU64));
    assert!(
        is_send!(dyn Fn() + Send) && !is_send!(dyn Fn()),
        "trait objects carry Send explicitly"
    );
}

fn main() {
    let questions: [(&str, fn()); 3] = [
        ("Q18 async vs threads", q18_async_vs_threads),
        ("Q19 cancellation", q19_cancellation),
        ("Q20 Send/Sync", q20_send_sync),
    ];
    for (name, f) in questions {
        f();
        println!("{name}: ok");
    }
    println!("all {} concurrency questions verified", questions.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_token_ends_a_long_sleep_and_drop_cancels() {
        let t = CancelToken::new();
        {
            let _guard = CancelOnDrop(CancelToken(t.0.clone()));
            assert!(!t.is_cancelled());
        }
        assert!(t.is_cancelled(), "the guard cancelled on drop");
        assert!(
            t.sleep(Duration::from_secs(3600)),
            "returns at once: already cancelled"
        );
    }

    #[test]
    fn the_send_sync_table_holds() {
        assert!(!is_send!(std::rc::Rc<i32>) && !is_sync!(std::rc::Rc<i32>));
        assert!(is_send!(std::cell::Cell<i32>) && !is_sync!(std::cell::Cell<i32>));
        assert!(
            is_sync!(Mutex<std::cell::Cell<i32>>),
            "a Mutex makes a Send type Sync"
        );
        assert!(!is_send!(std::sync::MutexGuard<'static, i32>));
        assert!(!is_send!(Arc<std::cell::RefCell<i32>>));
        assert!(is_send!(RawBox) && !is_sync!(RawBox));
    }
}
