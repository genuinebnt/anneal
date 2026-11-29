//! RECIPE 5260 (interview): concurrency interview questions: a writer-preferring RW lock, dining philosophers, and threads that take turns (FooBar, ZeroEvenOdd).
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_locks_and_turns
//! COMMON USES: read-mostly config behind an RW lock, lock ordering against deadlock, hand-offs between worker threads.
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Practice: the LeetCode "Concurrency" problem list (FooBar, ZeroEvenOdd, print in order); named only, the site refuses automated link checks.
//! Part 2 of 7 of the concurrency questions. Before: concurrency_interview_questions.rs (Q1-Q3). Next: concurrency_interview_questions_building_primitives.rs (Q8-Q11).
//!
//! TRY NEXT:
//!   - [S] In Q4 make readers preferred instead of writers (drop the `writers_waiting` check). Predict the order log of the starvation test, run it, and name the system symptom (a hot read path starves config reloads).
//!
//! QUESTION BANK
//! Q4. Build a reader-writer lock and explain writer starvation and fairness. [Hard] [asked: common]
//! Q5. Dining philosophers: avoid deadlock. [Medium] [asked: very common]
//! Q6. Two threads print "foo" and "bar" alternately n times (FooBar). [Medium] [asked: very common]
//! Q7. Three threads print 0, odd, even to produce 0102030405... (ZeroEvenOdd). [Medium] [asked: common]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Q4. reader-writer lock, fairness
// ---------------------------------------------------------------------------
/// ANSWER: state `(readers, writer_active, writers_waiting)` under a Mutex + Condvar. READER-PREFERRING: readers enter whenever no writer
/// is ACTIVE: a steady stream of readers starves writers forever. WRITER-PREFERRING (below): new readers also wait while a writer is
/// QUEUED, so writers get through, at the price of reader latency spikes and a reader-lock-recursion deadlock (a reader that re-enters
/// while a writer waits blocks on itself). FAIR (FIFO) locks use tickets. `std::sync::RwLock` leaves the policy to the OS (documented as unspecified).
///
/// REALLY TESTING: starvation reasoning, not syntax.
/// WRONG: "RwLock is always faster than Mutex" (it is slower under short critical sections and writer-heavy loads).
/// FOLLOW-UP: `parking_lot::RwLock` is eventually fair; seqlocks avoid reader locks entirely (see `seqlock_and_priority_inversion`).
struct WpRwLock {
    st: Mutex<(usize, bool, usize)>, // readers, writer_active, writers_waiting
    cv: Condvar,
}
impl WpRwLock {
    fn new() -> Self {
        WpRwLock {
            st: Mutex::new((0, false, 0)),
            cv: Condvar::new(),
        }
    }
    fn read_lock(&self) {
        let mut g = self.st.lock().unwrap();
        while g.1 || g.2 > 0 {
            g = self.cv.wait(g).unwrap();
        }
        g.0 += 1;
    }
    fn read_unlock(&self) {
        let mut g = self.st.lock().unwrap();
        g.0 -= 1;
        if g.0 == 0 {
            self.cv.notify_all();
        }
    }
    fn write_lock(&self) {
        let mut g = self.st.lock().unwrap();
        g.2 += 1;
        while g.1 || g.0 > 0 {
            g = self.cv.wait(g).unwrap();
        }
        g.2 -= 1;
        g.1 = true;
    }
    fn write_unlock(&self) {
        self.st.lock().unwrap().1 = false;
        self.cv.notify_all();
    }
    fn writers_waiting(&self) -> usize {
        self.st.lock().unwrap().2
    }
}
fn q4_rwlock() {
    // deterministic starvation test: a queued writer must block NEW readers
    let l = Arc::new(WpRwLock::new());
    let log = Arc::new(Mutex::new(Vec::new()));
    l.read_lock(); // reader A holds
    let w = {
        let (l, log) = (l.clone(), log.clone());
        thread::spawn(move || {
            l.write_lock();
            log.lock().unwrap().push("writer");
            l.write_unlock();
        })
    };
    while l.writers_waiting() == 0 {
        thread::yield_now(); // wait until the writer is queued
    }
    let b = {
        let (l, log) = (l.clone(), log.clone());
        thread::spawn(move || {
            l.read_lock();
            log.lock().unwrap().push("reader B");
            l.read_unlock();
        })
    };
    thread::sleep(Duration::from_millis(30));
    assert!(
        log.lock().unwrap().is_empty(),
        "reader B must not overtake the queued writer"
    );
    l.read_unlock(); // A leaves: writer goes first, then B
    w.join().unwrap();
    b.join().unwrap();
    assert_eq!(*log.lock().unwrap(), ["writer", "reader B"]);
    // exclusion invariant under load: writers keep two counters equal only between writes
    let (a, bb) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let hs: Vec<_> = (0..6)
        .map(|i| {
            let (l, a, b) = (l.clone(), a.clone(), bb.clone());
            thread::spawn(move || {
                for _ in 0..3000 {
                    if i < 2 {
                        l.write_lock();
                        a.fetch_add(1, Relaxed);
                        thread::yield_now();
                        b.fetch_add(1, Relaxed);
                        l.write_unlock();
                    } else {
                        l.read_lock();
                        assert_eq!(
                            a.load(Relaxed),
                            b.load(Relaxed),
                            "reader observed a writer mid-update"
                        );
                        l.read_unlock();
                    }
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(a.load(Relaxed), 6000);
}

// ---------------------------------------------------------------------------
// Q5. dining philosophers
// ---------------------------------------------------------------------------
/// ANSWER: deadlock needs a CYCLE of waits (everyone holds the left fork, waits for the right). Break any Coffman condition. The cleanest:
/// impose a GLOBAL ORDER on forks and always take the lower-numbered one first (breaks circular wait). Others: a waiter semaphore allowing at
/// most N-1 diners, `try_lock` + back-off (livelock risk), or one philosopher left-handed (same as ordering).
///
/// REALLY TESTING: do you name the 4 Coffman conditions and use lock ordering rather than timeouts?
/// WRONG: "just add a sleep", or a global lock around eating (correct but no concurrency).
/// FOLLOW-UP: how do you prove starvation-freedom? You need fairness (ticket lock); ordering alone gives deadlock-freedom only.
fn q5_philosophers() {
    const N: usize = 5;
    let forks: Arc<Vec<Mutex<()>>> = Arc::new((0..N).map(|_| Mutex::new(())).collect());
    let eating: Arc<Vec<AtomicBool>> = Arc::new((0..N).map(|_| AtomicBool::new(false)).collect());
    let meals = Arc::new((0..N).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    let hs: Vec<_> = (0..N)
        .map(|i| {
            let (forks, eating, meals) = (forks.clone(), eating.clone(), meals.clone());
            thread::spawn(move || {
                let (l, r) = (i, (i + 1) % N);
                let (first, second) = (l.min(r), l.max(r)); // global order: the ONLY line that matters
                for _ in 0..2000 {
                    let _a = forks[first].lock().unwrap();
                    let _b = forks[second].lock().unwrap();
                    eating[i].store(true, SeqCst);
                    assert!(
                        !eating[l.checked_sub(1).unwrap_or(N - 1)].load(SeqCst)
                            && !eating[r].load(SeqCst),
                        "two neighbours eating at once"
                    );
                    meals[i].fetch_add(1, Relaxed);
                    eating[i].store(false, SeqCst);
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap()); // finishing at all proves no deadlock
    assert!(meals.iter().all(|m| m.load(Relaxed) == 2000));
}

// ---------------------------------------------------------------------------
// Q6. FooBar
// ---------------------------------------------------------------------------
/// ANSWER: a shared TURN variable under a Mutex + Condvar. Each thread waits for its turn (`wait_while`), does its print, flips the turn, `notify_all`
/// (two waiters on one condvar, so `notify_one` could wake the wrong one). Two semaphores/channels work too: each thread owns a "go" token.
///
/// REALLY TESTING: coordination of ordering with a predicate, not sleeping.
/// WRONG: `thread::sleep` to order output; busy-spinning on an unsynchronised bool.
/// FOLLOW-UP: generalise to N threads in a ring (turn = i mod N), as in Q7.
fn q6_foobar() {
    let n = 200;
    let st = Arc::new((Mutex::new(true), Condvar::new())); // true = foo's turn
    let out = Arc::new(Mutex::new(String::new()));
    let mk = |is_foo: bool, word: &'static str| {
        let (st, out) = (st.clone(), out.clone());
        thread::spawn(move || {
            for _ in 0..n {
                let g =
                    st.1.wait_while(st.0.lock().unwrap(), |turn| *turn != is_foo)
                        .unwrap();
                out.lock().unwrap().push_str(word);
                let mut g = g;
                *g = !is_foo;
                st.1.notify_all();
            }
        })
    };
    let (a, b) = (mk(true, "foo"), mk(false, "bar"));
    a.join().unwrap();
    b.join().unwrap();
    assert_eq!(*out.lock().unwrap(), "foobar".repeat(n));
}

// ---------------------------------------------------------------------------
// Q7. ZeroEvenOdd
// ---------------------------------------------------------------------------
/// ANSWER: a state machine `turn in {Zero, Odd, Even}` plus a counter. Zero prints 0 and chooses the next turn from the parity of the next
/// number; odd/even print their number and hand the turn back to Zero. `notify_all` because three threads wait on one condvar.
///
/// REALLY TESTING: generalising Q6 to a state machine and not deadlocking when `n` is odd or even (each worker must stop after ITS last number).
/// WRONG: workers looping `while i <= n` without a predicate on turn; zero thread that never exits.
/// FOLLOW-UP: rewrite with three channels: each thread blocks on `recv` and sends a token to the next.
#[derive(PartialEq, Clone, Copy)]
enum Turn {
    Zero,
    Odd,
    Even,
}
fn zero_even_odd(n: u32) -> String {
    let st = Arc::new((Mutex::new((Turn::Zero, 1u32)), Condvar::new()));
    let out = Arc::new(Mutex::new(String::new()));
    let zero = {
        let (st, out) = (st.clone(), out.clone());
        thread::spawn(move || {
            for _ in 1..=n {
                let mut g =
                    st.1.wait_while(st.0.lock().unwrap(), |s| s.0 != Turn::Zero)
                        .unwrap();
                out.lock().unwrap().push('0');
                g.0 = if g.1 % 2 == 1 { Turn::Odd } else { Turn::Even };
                st.1.notify_all();
            }
        })
    };
    let worker = |me: Turn, start: u32| {
        let (st, out) = (st.clone(), out.clone());
        thread::spawn(move || {
            for k in (start..=n).step_by(2) {
                let mut g =
                    st.1.wait_while(st.0.lock().unwrap(), |s| s.0 != me)
                        .unwrap();
                out.lock().unwrap().push_str(&k.to_string());
                g.1 += 1;
                g.0 = Turn::Zero;
                st.1.notify_all();
            }
        })
    };
    let (o, e) = (worker(Turn::Odd, 1), worker(Turn::Even, 2));
    for h in [zero, o, e] {
        h.join().unwrap();
    }
    out.lock().unwrap().clone()
}
fn q7_zero_even_odd() {
    assert_eq!(zero_even_odd(5), "0102030405");
    assert_eq!(zero_even_odd(6), "010203040506");
    assert_eq!(zero_even_odd(1), "01");
    let expect: String = (1..=40).map(|i| format!("0{i}")).collect();
    assert_eq!(zero_even_odd(40), expect);
}

fn main() {
    let questions: [(&str, fn()); 4] = [
        ("Q4  writer-preferring RwLock", q4_rwlock),
        ("Q5  dining philosophers", q5_philosophers),
        ("Q6  FooBar", q6_foobar),
        ("Q7  ZeroEvenOdd", q7_zero_even_odd),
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
    fn zero_even_odd_stops_cleanly_for_odd_and_even_n() {
        assert_eq!(zero_even_odd(1), "01");
        assert_eq!(zero_even_odd(4), "01020304");
        assert_eq!(zero_even_odd(10), "010203040506070809010"); // a zero before every number, 10 too
    }

    #[test]
    fn readers_share_the_lock_and_a_writer_gets_it_alone() {
        let l = WpRwLock::new();
        l.read_lock();
        l.read_lock(); // two readers at once, no writer waiting: no blocking
        l.read_unlock();
        l.read_unlock();
        l.write_lock();
        assert_eq!(
            l.writers_waiting(),
            0,
            "the writer left the queue when it got in"
        );
        l.write_unlock();
    }
}
