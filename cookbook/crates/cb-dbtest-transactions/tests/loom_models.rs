//! Shape 3: model checking with loom. Random thread tests run a few thousand schedules out of astronomically many; loom runs
//! all of them (up to a preemption bound), on loom's own atomics. A bug that needs one rare interleaving is found every time.
//! Two database mechanisms, each with a correct and a broken version: a timestamp allocator and a publish flag.
use loom::sync::Arc;
use loom::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use loom::thread;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn loom_finds_bug(f: impl Fn() + Sync + Send + 'static) -> bool {
    catch_unwind(AssertUnwindSafe(|| loom::model(f))).is_err()
}

/// A commit-timestamp oracle: every transaction must get a distinct, increasing timestamp.
fn oracle(correct: bool) {
    let ts = Arc::new(AtomicU64::new(0));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let ts = ts.clone();
            thread::spawn(move || {
                if correct {
                    ts.fetch_add(1, Ordering::SeqCst)
                } else {
                    let t = ts.load(Ordering::SeqCst); // BUG: read, then write: two threads read the same value
                    ts.store(t + 1, Ordering::SeqCst);
                    t
                }
            })
        })
        .collect();
    let got: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_ne!(got[0], got[1], "two transactions got the same commit timestamp {got:?}");
    assert_eq!(ts.load(Ordering::SeqCst), 2);
}

#[test]
fn the_fetch_add_oracle_is_correct_in_every_interleaving() {
    loom::model(|| oracle(true));
}

#[test]
fn the_load_store_oracle_is_broken_and_loom_finds_the_schedule() {
    assert!(loom_finds_bug(|| oracle(false)));
}

/// The publish pattern of a log buffer or a commit flag: a writer fills a slot, then sets a flag; a reader that sees the flag
/// must see the slot. With Release/Acquire this holds; with Relaxed on both sides the reader may see the flag and a stale slot.
fn publish(store_order: Ordering, load_order: Ordering) {
    let slot = Arc::new(AtomicUsize::new(0));
    let flag = Arc::new(AtomicUsize::new(0));
    let (s2, f2) = (slot.clone(), flag.clone());
    let w = thread::spawn(move || {
        s2.store(42, Ordering::Relaxed);
        f2.store(1, store_order);
    });
    if flag.load(load_order) == 1 {
        assert_eq!(slot.load(Ordering::Relaxed), 42, "the flag was visible but the data was not");
    }
    w.join().unwrap();
}

#[test]
fn release_acquire_publishes_the_slot() {
    loom::model(|| publish(Ordering::Release, Ordering::Acquire));
}

#[test]
fn relaxed_publication_is_broken_and_loom_finds_it() {
    assert!(loom_finds_bug(|| publish(Ordering::Relaxed, Ordering::Relaxed)));
}
