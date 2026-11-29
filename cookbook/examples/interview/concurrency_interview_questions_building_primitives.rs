//! RECIPE 5261 (interview): concurrency interview questions: a reusable barrier, a counting semaphore, lazy one-time init, and a lock-order deadlock checker (lockdep).
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_building_primitives
//! COMMON USES: phased parallel jobs, connection limits, `OnceLock` statics, lock-order checkers (Linux lockdep).
//!
//! SPOILER: Q11 (lock-order graph) contains graph cycle detection (skip Q11 if you want to work that out yourself first).
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 3 of 7 of the concurrency questions. Before: concurrency_interview_questions_locks_and_turns.rs (Q4-Q7). Next: concurrency_interview_questions_parallel_work.rs (Q12-Q14).
//!
//! QUESTION BANK
//! Q8. Implement a reusable barrier from Mutex + Condvar. [Medium] [asked: common]
//! Q9. Implement a counting semaphore from Mutex + Condvar. [Medium] [asked: common]
//! Q10. Lazy one-time initialisation: `OnceLock`, and why double-checked locking needs Acquire/Release. [Medium] [asked: very common]
//! Q11. Detect potential deadlocks from lock acquisition order (lockdep). [Hard] [asked: common]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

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
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
/// True if `f` panics (its message is not printed).
fn panics(f: impl FnOnce()) -> bool {
    quiet(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err())
}
fn quiet<R>(f: impl FnOnce() -> R) -> R {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = f();
    std::panic::set_hook(old);
    r
}

// ---------------------------------------------------------------------------
// Q8. reusable barrier
// ---------------------------------------------------------------------------
/// ANSWER: count arrivals; the LAST arrival resets the count, bumps a GENERATION number and `notify_all`s. Waiters wait until the generation
/// changes, not until `count == n`: the last arrival resets the count, and a fast thread can start the next round before a slow one wakes,
/// so the slow one may never see the value it waits for. That is the reuse bug. `std::sync::Barrier` works this way, and its `wait` result
/// has `is_leader()`.
///
/// REALLY TESTING: the generation counter (reusability) and predicate-loop discipline.
/// WRONG: a one-shot barrier built on a bare counter and `wait` without a predicate.
/// FOLLOW-UP: tree/sense-reversing barriers for many cores; phasers.
struct Barrier {
    st: Mutex<(usize, u64)>,
    cv: Condvar,
    n: usize,
}
impl Barrier {
    fn new(n: usize) -> Self {
        assert!(n > 0, "a barrier for nobody would never open");
        Barrier {
            st: Mutex::new((0, 0)),
            cv: Condvar::new(),
            n,
        }
    }
    fn wait(&self) -> bool {
        let mut g = self.st.lock().unwrap();
        let gen_ = g.1;
        g.0 += 1;
        if g.0 == self.n {
            g.0 = 0;
            g.1 += 1;
            self.cv.notify_all();
            true
        } else {
            let _g = self.cv.wait_while(g, |s| s.1 == gen_).unwrap();
            false
        }
    }
}
fn q8_barrier() {
    const T: usize = 6;
    const PHASES: usize = 200;
    let b = Arc::new(Barrier::new(T));
    let progress: Arc<Vec<AtomicUsize>> = Arc::new((0..T).map(|_| AtomicUsize::new(0)).collect());
    let leaders = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..T)
        .map(|i| {
            let (b, p, leaders) = (b.clone(), progress.clone(), leaders.clone());
            thread::spawn(move || {
                for phase in 1..=PHASES {
                    p[i].store(phase, SeqCst);
                    if b.wait() {
                        leaders.fetch_add(1, Relaxed);
                    }
                    // after the barrier EVERY thread has reached this phase, and none can start the next one yet
                    for j in 0..T {
                        let v = p[j].load(SeqCst);
                        assert!(
                            v == phase,
                            "thread {j} at phase {v} while we are past phase {phase}"
                        );
                    }
                    b.wait(); // second barrier so nobody starts the next phase's store early (keeps the check above exact)
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(
        leaders.load(Relaxed),
        PHASES,
        "exactly one leader per round"
    );
    assert!(
        panics(|| drop(Barrier::new(0))),
        "a barrier for 0 threads is refused"
    );
}

// ---------------------------------------------------------------------------
// Q9. semaphore
// ---------------------------------------------------------------------------
/// ANSWER: a permit count under a Mutex; `acquire` waits while count == 0 then decrements, `release` increments and `notify_one`.
/// Return an RAII guard so a panic or early return cannot leak a permit. A semaphore with 1 permit is NOT a mutex: any thread may release it
/// (no ownership), which is both its power (signalling) and its danger.
///
/// REALLY TESTING: building a primitive from a lower one and RAII.
/// WRONG: busy-wait on an AtomicUsize with `yield_now`; releasing without a guard.
/// FOLLOW-UP: fairness (FIFO waiters), `tokio::sync::Semaphore` for async limits (see `joinset_semaphore`).
struct Semaphore {
    permits: Mutex<usize>,
    cv: Condvar,
}
struct Permit<'a>(&'a Semaphore);
impl Semaphore {
    fn new(n: usize) -> Self {
        Semaphore {
            permits: Mutex::new(n),
            cv: Condvar::new(),
        }
    }
    fn acquire(&self) -> Permit<'_> {
        let mut g = self
            .cv
            .wait_while(self.permits.lock().unwrap(), |p| *p == 0)
            .unwrap();
        *g -= 1;
        Permit(self)
    }
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.permits.lock().unwrap() += 1;
        self.0.cv.notify_one();
    }
}
fn q9_semaphore() {
    let sem = Arc::new(Semaphore::new(3));
    let (cur, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let hs: Vec<_> = (0..12)
        .map(|_| {
            let (sem, cur, peak) = (sem.clone(), cur.clone(), peak.clone());
            thread::spawn(move || {
                for _ in 0..200 {
                    let _p = sem.acquire();
                    let now = cur.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(now, SeqCst);
                    thread::yield_now();
                    cur.fetch_sub(1, SeqCst);
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert!(peak.load(SeqCst) <= 3, "more than 3 threads inside");
    assert_eq!(*sem.permits.lock().unwrap(), 3, "all permits returned");
}

// ---------------------------------------------------------------------------
// Q10. lazy init
// ---------------------------------------------------------------------------
/// ANSWER: in Rust use `OnceLock`/`LazyLock` (the closure runs exactly once; other callers block until it finishes, then all see the value).
/// Double-checked locking by hand: fast path `if ready.load(Acquire)`; slow path takes a lock, re-checks, initialises, then
/// `ready.store(true, Release)`. The Release/Acquire pair is what makes the initialised DATA visible to a thread that only saw the flag. With
/// Relaxed the reader could see `ready == true` but stale data (on weak-memory CPUs; the compiler may also reorder).
///
/// REALLY TESTING: why plain `static mut` + bool flag is a data race, and what Acquire/Release buy.
/// WRONG: `if !INIT { INIT = true; init() }`; a lazy global without synchronisation.
/// FOLLOW-UP: what if init panics? `OnceLock` stays uninitialised and the next caller retries (`Once` poisons).
struct ManualLazy {
    ready: AtomicBool,
    data: AtomicU64,
    lock: Mutex<()>,
    inits: AtomicUsize,
}
impl ManualLazy {
    fn get(&self) -> u64 {
        if self.ready.load(Acquire) {
            return self.data.load(Relaxed); // ordered after the flag by Acquire
        }
        let _g = self.lock.lock().unwrap();
        if !self.ready.load(Relaxed) {
            self.inits.fetch_add(1, Relaxed);
            self.data.store(42, Relaxed);
            self.ready.store(true, Release); // publishes `data`
        }
        self.data.load(Relaxed)
    }
}
fn q10_lazy() {
    static CELL: OnceLock<u64> = OnceLock::new();
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let hs: Vec<_> = (0..8)
        .map(|_| {
            thread::spawn(|| {
                *CELL.get_or_init(|| {
                    CALLS.fetch_add(1, Relaxed);
                    thread::sleep(Duration::from_millis(5));
                    7
                })
            })
        })
        .collect();
    assert!(hs.into_iter().all(|h| h.join().unwrap() == 7));
    assert_eq!(CALLS.load(Relaxed), 1);
    let l = Arc::new(ManualLazy {
        ready: AtomicBool::new(false),
        data: AtomicU64::new(0),
        lock: Mutex::new(()),
        inits: AtomicUsize::new(0),
    });
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let l = l.clone();
            thread::spawn(move || (0..1000).all(|_| l.get() == 42))
        })
        .collect();
    assert!(hs.into_iter().all(|h| h.join().unwrap()));
    assert_eq!(l.inits.load(Relaxed), 1);
}

// ---------------------------------------------------------------------------
// Q11. lock-order graph (lockdep)
// ---------------------------------------------------------------------------
/// ANSWER: deadlock potential = a CYCLE in the "lock A was held while acquiring lock B" graph, even if the deadlock never happened in this run.
/// Record an edge `h -> L` for every lock `h` the thread holds when it takes `L`; if adding the edge closes a cycle, report both orders.
/// This is the idea behind Linux lockdep. Prevention: a global lock hierarchy. Detection of an ACTUAL deadlock uses the wait-for graph
/// instead (thread -> lock it waits for -> thread that holds it), as `parking_lot`'s optional deadlock detector does.
///
/// REALLY TESTING: graph thinking; potential vs actual deadlock.
/// WRONG: relying on timeouts in production to "detect" deadlocks; reasoning only about two locks.
/// FOLLOW-UP: reader locks, trylock edges (do not create waits), lock classes instead of instances.
#[derive(Default)]
struct LockOrder {
    edges: HashMap<usize, HashSet<usize>>,
    held: HashMap<usize, Vec<usize>>, // thread -> locks held
}
impl LockOrder {
    fn reaches(&self, from: usize, to: usize) -> bool {
        let (mut stack, mut seen) = (vec![from], HashSet::new());
        while let Some(n) = stack.pop() {
            if n == to {
                return true;
            }
            if seen.insert(n) {
                stack.extend(self.edges.get(&n).into_iter().flatten().copied());
            }
        }
        false
    }
    /// Returns Err((held, wanted)) if taking `lock` closes a cycle.
    fn acquire(&mut self, th: usize, lock: usize) -> Result<(), (usize, usize)> {
        let held = self.held.entry(th).or_default().clone();
        for &h in &held {
            if self.reaches(lock, h) {
                return Err((h, lock)); // some thread took `lock` before `h` earlier: opposite order
            }
        }
        for &h in &held {
            self.edges.entry(h).or_default().insert(lock);
        }
        self.held.get_mut(&th).unwrap().push(lock);
        Ok(())
    }
    fn release(&mut self, th: usize, lock: usize) {
        self.held.get_mut(&th).unwrap().retain(|&l| l != lock);
    }
}
fn has_cycle(edges: &HashSet<(usize, usize)>, n: usize) -> bool {
    // Kahn: a graph is acyclic iff all nodes can be removed in indegree order
    let mut indeg = vec![0; n];
    edges.iter().for_each(|&(_, b)| indeg[b] += 1);
    let mut q: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut removed = 0;
    while let Some(x) = q.pop() {
        removed += 1;
        for &(a, b) in edges {
            if a == x {
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    q.push(b);
                }
            }
        }
    }
    removed != n
}
fn q11_lock_order() {
    let mut g = LockOrder::default();
    assert!(g.acquire(1, 10).is_ok() && g.acquire(1, 20).is_ok()); // T1: A then B
    g.release(1, 20);
    g.release(1, 10);
    assert!(g.acquire(2, 20).is_ok());
    assert_eq!(
        g.acquire(2, 10),
        Err((20, 10)),
        "T2 takes B then A: potential deadlock reported WITHOUT it happening"
    );
    // randomised: the incremental detector fires iff the union of all threads' ordering edges has a cycle
    let mut r = Rng(99);
    let mut outcomes = [0u32; 2]; // [clean histories, rejected histories]: both must occur or the comparison is vacuous
    for _ in 0..500 {
        let mut g = LockOrder::default();
        let mut edges = HashSet::new();
        let mut detected = false;
        'outer: for th in 0..4 {
            let seq: Vec<usize> = {
                let mut v: Vec<usize> = (0..5).collect();
                for i in (1..5).rev() {
                    v.swap(i, r.below(i as u64 + 1) as usize);
                }
                v.truncate(2 + r.below(3) as usize);
                v
            };
            for (i, &l) in seq.iter().enumerate() {
                // the oracle graph holds every ATTEMPTED ordering edge: record them before asking, because the
                // rejected acquisition is exactly the one whose edges close the cycle
                assert!(
                    !has_cycle(&edges, 5),
                    "the detector accepted an acquisition that closed a cycle"
                );
                (0..i).for_each(|j| {
                    edges.insert((seq[j], l));
                });
                if g.acquire(th, l).is_err() {
                    detected = true;
                    break 'outer;
                }
            }
        }
        assert_eq!(
            detected,
            has_cycle(&edges, 5),
            "incremental detector disagrees with the full-graph check"
        );
        outcomes[usize::from(detected)] += 1;
    }
    assert!(
        outcomes.iter().all(|&n| n > 20),
        "random histories must exercise both verdicts: {outcomes:?}"
    );
}

fn main() {
    let questions: [(&str, fn()); 4] = [
        ("Q8  barrier", q8_barrier),
        ("Q9  semaphore", q9_semaphore),
        ("Q10 lazy init", q10_lazy),
        ("Q11 lock-order graph", q11_lock_order),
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
    fn each_barrier_round_has_exactly_one_leader() {
        let (b, leaders) = (Barrier::new(3), AtomicUsize::new(0));
        thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    for _ in 0..50 {
                        if b.wait() {
                            leaders.fetch_add(1, Relaxed);
                        }
                    }
                });
            }
        });
        assert_eq!(
            leaders.load(Relaxed),
            50,
            "one leader per round, and the barrier is reusable"
        );
    }

    #[test]
    fn a_dropped_permit_goes_back_to_the_semaphore() {
        let s = Semaphore::new(1);
        {
            let _p = s.acquire();
            assert_eq!(*s.permits.lock().unwrap(), 0);
        }
        assert_eq!(*s.permits.lock().unwrap(), 1);
    }

    #[test]
    fn opposite_lock_orders_are_reported_before_any_deadlock() {
        let mut lo = LockOrder::default();
        assert!(lo.acquire(0, 1).is_ok() && lo.acquire(0, 2).is_ok()); // thread 0: 1 then 2
        lo.release(0, 2);
        lo.release(0, 1);
        assert!(lo.acquire(1, 2).is_ok());
        assert_eq!(
            lo.acquire(1, 1),
            Err((2, 1)),
            "thread 1 takes 1 while holding 2"
        );
        let mut e: HashSet<(usize, usize)> = [(0, 1), (1, 2)].into();
        assert!(!has_cycle(&e, 3));
        e.insert((2, 0));
        assert!(has_cycle(&e, 3));
    }
}
