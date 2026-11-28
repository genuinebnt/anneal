//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and
//! prints one row per check. Each panics with a message that says what went wrong. Most drive the schedule
//! themselves, through a waker or a test hook; time limits only turn a hang into a failure.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

use lifecycle::BoomOnDrop;

// The checks, by the part of the runtime they test.
mod differential; // the same programs on tokio and here
mod io; // the reactor and the sockets
mod lifecycle; // panics, abort, destructors, shutdown
mod scheduler; // tasks, workers, wakes, memory order
mod sync; // channels, semaphore, Notify, combinators
mod time; // timers, timeout, select

pub use differential::t_differential;
pub use io::{t_echo, t_two_waiters};
pub use lifecycle::{
    t_join_after_cleanup, t_panic_abort, t_panicking_destructors, t_shutdown,
    t_shutdown_strands_nothing,
};
pub use scheduler::{
    t_100k_tasks, t_batch_wake, t_root_wake_publishes, t_wake_hazards, t_wake_publishes,
    t_work_stealing, t_yield_order,
};
pub use sync::{t_dropped_receiver_drops_the_queue, t_sync, t_wakers_dropped_outside_locks};
pub use time::{
    t_cancelled_timers, t_manual_advance_wakes, t_timeout_cancel, t_timers_manual, t_timers_real,
    t_yielding_cannot_starve_timers,
};

/// One row per check that passed: its name and what it saw.
#[derive(Default)]
pub struct Report(Vec<(&'static str, String)>);
impl Report {
    fn add(&mut self, name: &'static str, detail: String) {
        self.0.push((name, detail));
    }
    /// The rows so far, in the order the checks ran.
    pub fn rows(&self) -> &[(&'static str, String)] {
        &self.0
    }
}

/// Keeps the checks' deliberate panics (messages that start with "boom", and a `BoomOnDrop` payload) off stderr.
/// Every other panic is printed as usual.
pub fn quiet_expected_panics() {
    // panicking tasks are expected here; keep the default hook from spamming stderr
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned());
        let expected = msg.as_deref().is_some_and(|m| m.starts_with("boom"));
        if !expected && !info.payload().is::<BoomOnDrop>() {
            default_hook(info); // only the deliberate "boom" panics are silenced
        }
    }));
}
pub(crate) struct DropGuard(Arc<AtomicUsize>);
impl Drop for DropGuard {
    fn drop(&mut self) {
        self.0.fetch_add(1, SeqCst);
    }
}
pub(crate) fn spin_for(d: Duration) {
    let t = Instant::now();
    while t.elapsed() < d {
        std::hint::spin_loop();
    }
}

/// Turns a hang into a failure. The limit only matters when a check is failing.
pub(crate) fn within(what: &str, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    let t = thread::spawn(move || {
        f();
        let _ = tx.send(());
    });
    if rx.recv_timeout(Duration::from_secs(20)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
        panic!("{what}: hung");
    }
    t.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
}

/// A waker that runs a closure, so a check can look at the world at the exact moment of a wake.
struct OnWake<F: Fn() + Send + Sync>(F);
impl<F: Fn() + Send + Sync + 'static> Wake for OnWake<F> {
    fn wake(self: Arc<Self>) {
        (self.0)()
    }
}
pub(crate) fn on_wake(f: impl Fn() + Send + Sync + 'static) -> Waker {
    Waker::from(Arc::new(OnWake(f)))
}
pub(crate) fn counting_waker() -> (Arc<AtomicUsize>, Waker) {
    let n = Arc::new(AtomicUsize::new(0));
    let m = n.clone();
    (
        n,
        on_wake(move || {
            m.fetch_add(1, SeqCst);
        }),
    )
}
pub(crate) fn poll_with<F: Future + Unpin>(f: &mut F, waker: &Waker) -> Poll<F::Output> {
    Pin::new(f).poll(&mut Context::from_waker(waker))
}

/// A future that is ready (or not) at once and whose destructor does what the check says.
pub(crate) struct Probe<D: FnMut()> {
    ready: bool,
    on_drop: D,
}
impl<D: FnMut() + Unpin> Future for Probe<D> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.ready {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
impl<D: FnMut()> Drop for Probe<D> {
    fn drop(&mut self) {
        (self.on_drop)()
    }
}
