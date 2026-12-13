//! RECIPE 5263 (interview): concurrency interview questions: which atomic ordering you need, the ABA problem, and one job done with a Mutex, a channel and an atomic.
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_atomics
//! COMMON USES: statistics counters and published flags, lock-free stacks with tagged indices, choosing how threads share state.
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 5 of 7 of the concurrency questions. Before: concurrency_interview_questions_parallel_work.rs (Q12-Q14). Next: concurrency_interview_questions_threads_and_send_sync.rs (Q18-Q20).
//!
//! QUESTION BANK
//! Q15. Which atomic ordering do you need for a counter? For publishing data? [Hard] [asked: very common]
//! Q16. What is the ABA problem? Reproduce it deterministically and fix it with a tag. [Hard] [asked: common]
//! Q17. `Arc<Mutex<T>>` vs channels vs atomics: same job three ways. [Medium] [asked: very common]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

// ---------------------------------------------------------------------------
// Q15. atomic orderings
// ---------------------------------------------------------------------------
/// ANSWER: Ordering says what OTHER memory operations become visible, not whether the atomic itself is atomic (every ordering is atomic).
/// - A pure statistics counter: `Relaxed`. Nobody uses the count to infer anything about other data.
/// - PUBLISHING data via a flag: writer `store(Release)` after writing the data, reader `load(Acquire)` before reading it. The pair creates
///   a happens-before edge.
/// - Several flags that must be seen in a single global order (Dekker/Peterson, store-buffering): `SeqCst`.
/// - Locks: lock = Acquire, unlock = Release.
/// - `fetch_add` is a single RMW: no lost updates at ANY ordering; `load` then `store` loses them.
///
/// x86 hides most mistakes (it is strong); ARM exposes them. Test with miri/loom, not by running on your laptop (see `memory_ordering_litmus`).
///
/// REALLY TESTING: whether you cargo-cult SeqCst everywhere or can justify the weakest sufficient ordering.
/// WRONG: "Relaxed is racy" (it is race-free, just unordered with other locations); "SeqCst makes the other thread see it faster" (no, ordering is not latency).
/// FOLLOW-UP: what does `fence(Acquire)` do? Orders prior relaxed loads before later operations (the seqlock reader uses it).
fn q15_orderings() {
    let c = Arc::new(AtomicU64::new(0));
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let c = c.clone();
            thread::spawn(move || {
                (0..100_000).for_each(|_| {
                    c.fetch_add(1, Relaxed);
                })
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(
        c.load(Relaxed),
        800_000,
        "fetch_add never loses updates, even Relaxed"
    );
    // load-then-store loses updates (the classic bug); we only assert the upper bound since the loss is probabilistic
    let c = Arc::new(AtomicU64::new(0));
    let hs: Vec<_> = (0..4)
        .map(|_| {
            let c = c.clone();
            thread::spawn(move || {
                for _ in 0..100_000 {
                    let v = c.load(Relaxed);
                    c.store(v + 1, Relaxed);
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert!(c.load(Relaxed) <= 400_000);
    println!(
        "   (load+store counter ended at {} of 400000)",
        c.load(Relaxed)
    );
    // message passing: Release/Acquire publication, repeated many times
    for round in 0..2000u64 {
        let (data, flag) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let reader = {
            let (data, flag) = (data.clone(), flag.clone());
            thread::spawn(move || {
                while !flag.load(Acquire) {
                    std::hint::spin_loop();
                }
                data.load(Relaxed)
            })
        };
        data.store(round + 1, Relaxed);
        flag.store(true, Release);
        assert_eq!(
            reader.join().unwrap(),
            round + 1,
            "data not published by Release/Acquire"
        );
    }
}

// ---------------------------------------------------------------------------
// Q16. ABA
// ---------------------------------------------------------------------------
/// ANSWER: a CAS checks that a location still holds the value I read earlier, not that NOTHING changed. If the value goes A -> B -> A in
/// between (typically a node freed and re-allocated at the same address/index) the CAS succeeds on stale assumptions. In a Treiber stack: T1
/// reads head=A, next=B and stalls; T2 pops A, pops B, pushes A back (now A.next=C); T1's CAS(head, A, B) succeeds and head=B, a node no longer
/// in the stack. Fixes: a TAG/version in the same word (double-width CAS or packed index+tag), hazard pointers or epochs (never reuse memory
/// while someone may hold it), garbage collection, or avoiding CAS-on-pointer designs. See `lockfree_stack_aba` and, mechanically proved, `model_checker_for_concurrent_code`.
///
/// REALLY TESTING: can you reproduce it by hand (a precise interleaving) and name the fixes?
/// WRONG: "ABA only matters with malloc" (any reuse of an index/slot has it); "the tag solves it forever" (it wraps after 2^bits CASes).
/// FOLLOW-UP: why does a garbage-collected language avoid it? The A node cannot be reused while T1 still references it.
struct ArenaStack {
    next: Vec<usize>,   // next[i] = index below node i (0 = none); nodes are 1..
    head: (usize, u32), // (node, tag)
}
impl ArenaStack {
    fn cas(&mut self, expect: (usize, u32), new_node: usize, tagged: bool) -> bool {
        let cur = if tagged { self.head } else { (self.head.0, 0) };
        let exp = if tagged { expect } else { (expect.0, 0) };
        if cur == exp {
            self.head = (new_node, self.head.1 + 1);
            true
        } else {
            false
        }
    }
}
fn aba_scenario(tagged: bool) -> ArenaStack {
    let mut s = ArenaStack {
        next: vec![0, 2, 3, 0],
        head: (1, 0),
    }; // A=1 -> B=2 -> C=3
    // T1 reads head and next, then is preempted
    let (t1_head, t1_next) = (s.head, s.next[s.head.0]);
    // T2 runs to completion: pop A, pop B, push A back on top of C
    let (a, b) = (s.head, s.head.0);
    let nb = s.next[b];
    assert!(s.cas(a, nb, tagged)); // pop A: head = B
    let b_head = s.head;
    let nb2 = s.next[b_head.0];
    assert!(s.cas(b_head, nb2, tagged)); // pop B: head = C
    s.next[1] = s.head.0; // A.next = C
    let c_head = s.head;
    assert!(s.cas(c_head, 1, tagged)); // push A: head = A (same node id as T1 saw)
    // T1 resumes
    let ok = s.cas(t1_head, t1_next, tagged);
    assert_eq!(
        ok, !tagged,
        "untagged CAS succeeds wrongly; tagged CAS must fail"
    );
    s
}
fn q16_aba() {
    let bad = aba_scenario(false);
    assert_eq!(
        bad.head.0, 2,
        "head now points at B, which was popped: corruption"
    );
    let good = aba_scenario(true);
    assert_eq!(
        good.head.0, 1,
        "tagged CAS failed as it should; head is still A"
    );
}

// ---------------------------------------------------------------------------
// Q17. Mutex vs channel vs atomic
// ---------------------------------------------------------------------------
/// ANSWER: same job (sum of squares 1..=N over 8 threads) three ways. `Arc<Mutex<u64>>`: simplest mental model, fine when the lock is held
/// briefly and rarely; contention grows with per-item locking. CHANNEL: threads send partial results, one owner accumulates: no shared mutable
/// state, natural for pipelines and back-pressure. ATOMIC: one RMW instruction, best for single counters/flags, useless for multi-word invariants.
/// Best of all: reduce LOCALLY (each thread sums its slice) and combine once. Rule of thumb: share memory with a lock for data, communicate
/// with channels for work/events, use atomics for flags and counters.
///
/// REALLY TESTING: judgement, and the observation that batching beats any primitive.
/// WRONG: "channels are always slower/faster"; locking per item in a hot loop.
/// FOLLOW-UP: when do channels deadlock? Unbounded growth, bounded cycles (A sends to B while B sends to A, both full).
fn q17_three_ways() {
    const N: u64 = 400_000;
    let expect: u64 = (1..=N).map(|i| i * i % 1000).sum();
    let slices: Vec<(u64, u64)> = (0..8).map(|t| (1 + t * N / 8, (t + 1) * N / 8)).collect();
    let t0 = Instant::now();
    let m = Arc::new(Mutex::new(0u64));
    thread::scope(|s| {
        for &(a, b) in &slices {
            let m = m.clone();
            s.spawn(move || (a..=b).for_each(|i| *m.lock().unwrap() += i * i % 1000)); // lock per item
        }
    });
    let t_mutex = t0.elapsed();
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    thread::scope(|s| {
        for &(a, b) in &slices {
            let tx = tx.clone();
            s.spawn(move || tx.send((a..=b).map(|i| i * i % 1000).sum::<u64>()).unwrap()); // one message per thread
        }
    });
    drop(tx);
    let via_channel: u64 = rx.iter().sum();
    let t_chan = t0.elapsed();
    let t0 = Instant::now();
    let at = AtomicU64::new(0);
    thread::scope(|s| {
        for &(a, b) in &slices {
            let at = &at;
            s.spawn(move || {
                (a..=b).for_each(|i| {
                    at.fetch_add(i * i % 1000, Relaxed); // atomic per item
                })
            });
        }
    });
    let t_atomic = t0.elapsed();
    assert_eq!(*m.lock().unwrap(), expect);
    assert_eq!(via_channel, expect);
    assert_eq!(at.load(Relaxed), expect);
    println!(
        "   mutex per item {t_mutex:?} | channel of partials {t_chan:?} | atomic per item {t_atomic:?} (printed only)"
    );
}

fn main() {
    let questions: [(&str, fn()); 3] = [
        ("Q15 atomic orderings", q15_orderings),
        ("Q16 ABA", q16_aba),
        ("Q17 mutex vs channel vs atomic", q17_three_ways),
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
    fn a_tag_makes_a_stale_cas_fail() {
        let mut s = ArenaStack {
            next: vec![0, 0],
            head: (1, 0),
        };
        assert!(s.cas((1, 0), 0, true));
        assert_eq!(s.head, (0, 1), "every successful CAS bumps the tag");
        assert!(!s.cas((0, 0), 1, true), "same node, old tag: refused");
        assert!(
            s.cas((0, 0), 1, false),
            "without the tag the stale CAS succeeds"
        );
    }

    #[test]
    fn aba_corrupts_the_untagged_stack_only() {
        assert_eq!(aba_scenario(false).head.0, 2, "head points at the popped B");
        assert_eq!(aba_scenario(true).head.0, 1);
    }
}
