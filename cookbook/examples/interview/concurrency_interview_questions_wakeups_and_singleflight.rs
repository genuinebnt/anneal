//! RECIPE 5265 (interview): concurrency interview questions: spurious and lost wakeups, and singleflight to stop a cache stampede.
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_wakeups_and_singleflight
//! COMMON USES: every Condvar wait loop, singleflight in caches (Go's `singleflight`, Rust's `moka`).
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 7 of 7 of the concurrency questions. Before: concurrency_interview_questions_threads_and_send_sync.rs (Q18-Q20).
//!
//! TRY NEXT:
//!   - [M] Port Q22's singleflight to a `tokio` version with `Shared<BoxFuture>`; what changes about cancellation if the leader task is dropped? Compare with `structured_concurrency_cancellation`.
//!
//! QUESTION BANK
//! Q21. What are spurious wakeups and lost wakeups? [Medium] [asked: very common]
//! Q22. Cache stampede: implement singleflight (collapse concurrent identical loads). [Hard] [asked: common]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Q21. spurious and lost wakeups
// ---------------------------------------------------------------------------
/// ANSWER: SPURIOUS wakeup: `Condvar::wait` may return without anyone notifying (allowed by POSIX/Windows, and implementations need it).
/// LOST wakeup: a `notify` sent when nobody is waiting is FORGOTTEN (condvars have no memory, unlike semaphores/channels). The cure for both is
/// the same: the PREDICATE lives in the mutex-protected state, you check it before waiting and re-check after every wake-up
/// (`while !pred { wait }` or `wait_while`). Then "notify before wait" is harmless because the waiter sees the predicate already true.
///
/// REALLY TESTING: the predicate pattern; why the check and the wait must be under the same mutex (atomic release-and-sleep).
/// WRONG: bare `cv.wait(g)` with no predicate; checking the flag, unlocking, then waiting (race window = lost wakeup).
/// FOLLOW-UP: notify_one vs notify_all, and thundering herd.
fn q21_wakeups() {
    let pair = Arc::new((Mutex::new(false), Condvar::new()));
    // notify BEFORE anyone waits: the signal is lost
    pair.1.notify_one();
    *pair.0.lock().unwrap() = true;
    let g = pair.0.lock().unwrap();
    // A wait that does not look at the state sleeps although it is already `true`. (`|_| true` ignores the state and, unlike one
    // `wait_timeout` call, goes back to sleep after a spurious wakeup, so the timeout is the only way out.)
    let (_g, res) = pair
        .1
        .wait_timeout_while(g, Duration::from_millis(30), |_| true)
        .unwrap();
    assert!(
        res.timed_out(),
        "a bare wait after a missed notify sleeps until the timeout (forever without one)"
    );
    drop(_g);
    // the predicate form returns immediately because it checks the state first
    let mut predicate_calls = 0;
    let g = pair
        .1
        .wait_while(pair.0.lock().unwrap(), |ready| {
            predicate_calls += 1;
            !*ready
        })
        .unwrap();
    drop(g);
    assert_eq!(
        predicate_calls, 1,
        "one check and no sleep: every wake-up would have re-run the predicate"
    );
    // stress: many waiters, notifications racing with waits, none may be lost
    let st = Arc::new((Mutex::new(0u32), Condvar::new()));
    let hs: Vec<_> = (1..=8u32)
        .map(|k| {
            let st = st.clone();
            thread::spawn(move || {
                let g = st.1.wait_while(st.0.lock().unwrap(), |n| *n < k).unwrap();
                assert!(*g >= k);
            })
        })
        .collect();
    for _ in 0..8 {
        *st.0.lock().unwrap() += 1;
        st.1.notify_all();
        thread::yield_now();
    }
    hs.into_iter().for_each(|h| h.join().unwrap());
}

// ---------------------------------------------------------------------------
// Q22. singleflight
// ---------------------------------------------------------------------------
/// ANSWER: when a hot cache key expires, N concurrent requests all miss and hit the database at once (cache STAMPEDE / thundering herd).
/// Singleflight: the first caller for a key becomes the LEADER and runs the loader OUTSIDE the map lock; later callers for the same key register as
/// followers and wait on the leader's slot; the leader publishes the value, removes the in-flight entry (so a later call reloads) and wakes everyone.
/// Add negative caching, jittered TTLs, or "serve stale while revalidating" for the rest of the stampede toolbox. Go's `x/sync/singleflight` is this.
///
/// REALLY TESTING: lock scope (never hold the map lock during the slow load), cleanup of the in-flight entry, error propagation.
/// WRONG: holding one global lock during the load (serialises unrelated keys); forgetting to remove the entry (the value never refreshes).
/// FOLLOW-UP: what if the leader panics? Followers must not wait forever. Here a drop guard marks the flight as abandoned and removes the
/// entry; each waiting follower then tries again with its own loader (one of them leads). Returning the error to all followers is the
/// other choice. A loader that never returns still blocks them all: real code adds a timeout.
enum Flight<V> {
    Loading,
    Done(V),
    Abandoned, // the leader panicked
}
type Slot<V> = Arc<(Mutex<Flight<V>>, Condvar)>;
/// Held by the leader. Dropping it ends the flight, whether the load returned or panicked.
struct Leading<'a, V> {
    group: &'a SingleFlight<V>,
    key: &'a str,
    slot: Slot<V>,
}
impl<V> Drop for Leading<'_, V> {
    fn drop(&mut self) {
        let mut state = self.slot.0.lock().unwrap();
        if matches!(*state, Flight::Loading) {
            *state = Flight::Abandoned;
        }
        drop(state);
        self.group.inflight.lock().unwrap().remove(self.key); // later calls start a fresh load
        self.slot.1.notify_all();
    }
}
struct SingleFlight<V> {
    inflight: Mutex<HashMap<String, Slot<V>>>,
    followers: AtomicUsize,
}
impl<V: Clone> SingleFlight<V> {
    fn new() -> Self {
        SingleFlight {
            inflight: Mutex::new(HashMap::new()),
            followers: AtomicUsize::new(0),
        }
    }
    fn call(&self, key: &str, load: impl FnOnce() -> V) -> V {
        loop {
            let (slot, leader) = {
                let mut m = self.inflight.lock().unwrap();
                match m.get(key) {
                    Some(s) => (s.clone(), false),
                    None => {
                        let s: Slot<V> = Arc::new((Mutex::new(Flight::Loading), Condvar::new()));
                        m.insert(key.to_string(), s.clone());
                        (s, true)
                    }
                }
            };
            if leader {
                let flight = Leading {
                    group: self,
                    key,
                    slot,
                };
                let v = load(); // slow work with NO lock held
                *flight.slot.0.lock().unwrap() = Flight::Done(v.clone());
                return v; // dropping `flight` removes the entry and wakes the followers
            }
            self.followers.fetch_add(1, SeqCst);
            let state = slot
                .1
                .wait_while(slot.0.lock().unwrap(), |s| matches!(s, Flight::Loading))
                .unwrap();
            if let Flight::Done(v) = &*state {
                return v.clone();
            }
        }
    }
}
fn q22_singleflight() {
    let sf = Arc::new(SingleFlight::<u64>::new());
    let loads = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let (sf, loads) = (sf.clone(), loads.clone());
            thread::spawn(move || {
                sf.call("hot", || {
                    loads.fetch_add(1, SeqCst);
                    while sf.followers.load(SeqCst) < 7 {
                        thread::yield_now(); // keep the load "slow" until all 7 others have joined: deterministic collapse
                    }
                    99
                })
            })
        })
        .collect();
    assert!(hs.into_iter().all(|h| h.join().unwrap() == 99));
    assert_eq!(
        loads.load(SeqCst),
        1,
        "8 concurrent requests collapsed into ONE load"
    );
    assert_eq!(
        sf.call("hot", || 100),
        100,
        "after completion a new call loads again (no caching here)"
    );
    assert!(sf.inflight.lock().unwrap().is_empty());
    // a leader that panics while a follower waits: the follower must finish with its own load, not hang
    let sf = Arc::new(SingleFlight::<u64>::new());
    let (leading_tx, leading_rx) = mpsc::channel();
    let leader = {
        let sf = sf.clone();
        thread::spawn(move || {
            sf.call("bad", || {
                leading_tx.send(()).unwrap();
                while sf.followers.load(SeqCst) < 1 {
                    thread::yield_now();
                }
                std::panic::resume_unwind(Box::new("the load failed")) // a panic without the printed message
            })
        })
    };
    leading_rx.recv().unwrap();
    let (got_tx, got_rx) = mpsc::channel();
    let follower = {
        let sf = sf.clone();
        thread::spawn(move || got_tx.send(sf.call("bad", || 5)).unwrap())
    };
    assert!(leader.join().is_err());
    // the time limit only turns a hang into a failure
    assert_eq!(
        got_rx.recv_timeout(Duration::from_secs(20)),
        Ok(5),
        "the follower is stuck behind a leader that is gone"
    );
    follower.join().unwrap();
    assert!(sf.inflight.lock().unwrap().is_empty());
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q21 spurious/lost wakeups", q21_wakeups),
        ("Q22 singleflight", q22_singleflight),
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
    fn followers_wait_for_the_leaders_value_and_never_load() {
        let sf = SingleFlight::new();
        let (started_tx, started_rx) = mpsc::channel();
        let results = thread::scope(|s| {
            let leader = s.spawn(|| {
                sf.call("k", || {
                    started_tx.send(()).unwrap();
                    while sf.followers.load(SeqCst) < 3 {
                        thread::yield_now(); // hold the flight open until every follower has joined
                    }
                    5
                })
            });
            started_rx.recv().unwrap(); // the slot is in the map now
            let followers: Vec<_> = (0..3)
                .map(|_| s.spawn(|| sf.call("k", || panic!("a follower must not load"))))
                .collect();
            let mut all = vec![leader.join().unwrap()];
            all.extend(followers.into_iter().map(|h| h.join().unwrap()));
            all
        });
        assert_eq!(results, [5, 5, 5, 5]);
    }

    #[test]
    fn a_finished_flight_is_forgotten_so_the_next_call_reloads() {
        let sf = SingleFlight::new();
        assert_eq!(sf.call("k", || 1), 1);
        assert_eq!(sf.call("k", || 2), 2);
        assert!(sf.inflight.lock().unwrap().is_empty());
    }
}
