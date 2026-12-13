//! Thread-local storage: what an access costs, and a counter that does not contend.
//!
//! A `thread_local!` value is found through a per-thread base register, so a hit is a load at a fixed offset. What differs is
//! what the compiler must check first. A `const`-initialized value with no destructor needs nothing: the access is a plain
//! address computation. A lazily initialized one needs a "has this been set up?" test on every access. One with a destructor
//! also needs to register that destructor the first time, and the runtime runs it when the thread exits.
//!
//! The use that matters is the hot counter. A shared atomic counter is correct and slow once threads share it (the cache line
//! moves). A thread-local counter is fast and invisible to other threads. The pattern that joins them is a *batch*: count in
//! the thread-local, and add it to the shared total when it reaches a threshold, when the thread exits, and on request. The
//! shared total then lags by up to `threshold` per thread, which is the price, and is stated in the API.
//!
//! One trap is measured in the tests. A thread-local destructor runs when the thread exits, but `std::thread::scope` is
//! allowed to return before it runs. Only `JoinHandle::join` waits for it.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};

thread_local! {
    static CONST_CELL: Cell<u64> = const { Cell::new(0) };
    #[allow(clippy::missing_const_for_thread_local)]
    static LAZY_CELL: Cell<u64> = Cell::new(0);
    static WITH_DROP: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// ns per access for each flavour of thread-local and for the alternatives, one thread, 1,000 accesses per measurement.
pub fn access_costs() -> Vec<(&'static str, f64)> {
    use crate::ns_per;
    use std::hint::black_box;
    let atomic = AtomicU64::new(0);
    let mut local = 0u64;
    vec![
        ("local variable", ns_per(1000.0, || for _ in 0..1000 { local = black_box(local) + 1 })),
        ("thread_local const Cell", ns_per(1000.0, || for _ in 0..1000 { CONST_CELL.with(|c| c.set(black_box(c.get()) + 1)) })),
        ("thread_local lazy Cell", ns_per(1000.0, || for _ in 0..1000 { LAZY_CELL.with(|c| c.set(black_box(c.get()) + 1)) })),
        ("thread_local const RefCell<Vec> (has Drop)", ns_per(1000.0, || for _ in 0..1000 { WITH_DROP.with(|v| { let mut v = v.borrow_mut(); v.clear(); v.push(black_box(1)); }) })),
        ("shared AtomicU64 fetch_add Relaxed", ns_per(1000.0, || for _ in 0..1000 { atomic.fetch_add(1, Ordering::Relaxed); })),
    ]
}

/// How many increments a thread keeps before adding them to the shared total.
pub const FLUSH_AT: u64 = 1024;

pub struct BatchedCounter {
    total: AtomicU64,
    id: u64,
}

struct Pending {
    counts: RefCell<Vec<(u64, u64, &'static AtomicU64)>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        for (_, n, total) in self.counts.borrow_mut().drain(..) {
            total.fetch_add(n, Ordering::Relaxed);
        }
    }
}

thread_local! {
    static PENDING: Pending = const { Pending { counts: RefCell::new(Vec::new()) } };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl BatchedCounter {
    /// The counter lives for the whole program (it is leaked), so that thread-local destructors can still reach it.
    pub fn new() -> &'static BatchedCounter {
        Box::leak(Box::new(BatchedCounter { total: AtomicU64::new(0), id: NEXT_ID.fetch_add(1, Ordering::Relaxed) }))
    }

    pub fn incr(&'static self) {
        PENDING.with(|p| {
            let mut counts = p.counts.borrow_mut();
            let slot = match counts.iter().position(|(id, _, _)| *id == self.id) {
                Some(i) => i,
                None => {
                    counts.push((self.id, 0, &self.total));
                    counts.len() - 1
                }
            };
            counts[slot].1 += 1;
            if counts[slot].1 >= FLUSH_AT {
                self.total.fetch_add(counts[slot].1, Ordering::Relaxed);
                counts[slot].1 = 0;
            }
        });
    }

    /// Adds this thread's pending count to the total now.
    pub fn flush(&'static self) {
        PENDING.with(|p| {
            for (id, n, total) in p.counts.borrow_mut().iter_mut() {
                if *id == self.id && *n > 0 {
                    total.fetch_add(*n, Ordering::Relaxed);
                    *n = 0;
                }
            }
        });
    }

    /// The total as other threads have flushed it: it may lag by up to `FLUSH_AT - 1` per thread.
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }
}

/// Wall ns per increment per thread, for a counter kind, threads and increments per thread.
pub fn run_counter(kind: Kind, threads: usize, ops: u64) -> (f64, u64) {
    let t0 = std::time::Instant::now();
    let total = match kind {
        Kind::SharedAtomic => {
            let a = AtomicU64::new(0);
            std::thread::scope(|s| {
                for _ in 0..threads {
                    s.spawn(|| (0..ops).for_each(|_| { a.fetch_add(1, Ordering::Relaxed); }));
                }
            });
            a.load(Ordering::Relaxed)
        }
        Kind::SharedMutex => {
            let m = std::sync::Mutex::new(0u64);
            std::thread::scope(|s| {
                for _ in 0..threads {
                    s.spawn(|| (0..ops).for_each(|_| *m.lock().unwrap() += 1));
                }
            });
            let v = *m.lock().unwrap();
            v
        }
        Kind::Batched => {
            let c = BatchedCounter::new();
            let hs: Vec<_> = (0..threads).map(|_| std::thread::spawn(move || (0..ops).for_each(|_| c.incr()))).collect();
            hs.into_iter().for_each(|h| h.join().unwrap());
            c.total()
        }
    };
    (t0.elapsed().as_nanos() as f64 / ops as f64, total)
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    SharedAtomic,
    SharedMutex,
    Batched,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_counts_exactly_after_the_threads_are_joined() {
        for kind in [Kind::SharedAtomic, Kind::SharedMutex, Kind::Batched] {
            for threads in [1, 4] {
                assert_eq!(run_counter(kind, threads, 100_000).1, threads as u64 * 100_000, "{kind:?} x {threads}");
            }
        }
    }

    #[test]
    fn the_total_lags_until_flushed() {
        let c = BatchedCounter::new();
        let h = std::thread::spawn(move || {
            for _ in 0..(FLUSH_AT - 1) {
                c.incr();
            }
            let before = c.total();
            c.flush();
            (before, c.total())
        });
        assert_eq!(h.join().unwrap(), (0, FLUSH_AT - 1));
    }

    #[test]
    fn two_counters_do_not_mix() {
        let (a, b) = (BatchedCounter::new(), BatchedCounter::new());
        let h = std::thread::spawn(move || {
            for _ in 0..3000 {
                a.incr();
            }
            for _ in 0..5000 {
                b.incr();
            }
        });
        h.join().unwrap();
        assert_eq!(a.total(), 3000);
        assert_eq!(b.total(), 5000);
    }

    #[test]
    fn join_waits_for_thread_local_destructors_so_nothing_is_lost() {
        let c = BatchedCounter::new();
        let hs: Vec<_> = (0..8).map(|_| std::thread::spawn(move || (0..777).for_each(|_| c.incr()))).collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        assert_eq!(c.total(), 8 * 777);
    }
}
