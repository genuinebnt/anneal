//! What the checks count: polls, concurrent polls (which must never happen), live tasks and live runtime threads.
//! `spawn_thread` starts every thread a runtime owns, so the checks can prove that a dropped runtime joined them all.

use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicIsize, AtomicU64, AtomicUsize};
use std::thread;

pub(crate) static POLL_VIOLATIONS: AtomicUsize = AtomicUsize::new(0);
pub(crate) static TOTAL_POLLS: AtomicU64 = AtomicU64::new(0);
pub(crate) static LIVE_TASKS: AtomicIsize = AtomicIsize::new(0);
pub(crate) static LIVE_THREADS: AtomicIsize = AtomicIsize::new(0);

/// Task polls so far, in every runtime of this process.
pub fn total_polls() -> u64 {
    TOTAL_POLLS.load(Relaxed)
}
/// Times two threads were inside one task's poll at once. Always 0, or the task state machine is broken.
pub fn poll_violations() -> usize {
    POLL_VIOLATIONS.load(SeqCst)
}
/// Tasks created and not yet freed.
pub fn live_tasks() -> isize {
    LIVE_TASKS.load(SeqCst)
}
/// Runtime threads (workers, timer drivers, reactors) started and not yet finished.
pub fn live_threads() -> isize {
    LIVE_THREADS.load(SeqCst)
}

/// Starts a thread that a runtime owns, and counts it while it runs.
pub(crate) fn spawn_thread(
    name: String,
    f: impl FnOnce() + Send + 'static,
) -> thread::JoinHandle<()> {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            LIVE_THREADS.fetch_sub(1, SeqCst);
        }
    }
    LIVE_THREADS.fetch_add(1, SeqCst);
    thread::Builder::new()
        .name(name)
        .spawn(move || {
            let _g = Guard;
            f()
        })
        .expect("spawn thread")
}
