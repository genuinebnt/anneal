//! Checks of how tasks end: panics, abort, panicking destructors, the join-after-cleanup order, and shutdown.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize};
use std::task::Poll;
use std::time::Duration;

use crate::checks::{DropGuard, Probe, Report, counting_waker, on_wake, poll_with, within};
use crate::combinators::yield_now;
use crate::context::{Handle, spawn};
use crate::counters::LIVE_THREADS;
use crate::join::JoinError;
use crate::local::LocalRuntime;
use crate::multi_thread::Runtime;
use crate::sync::oneshot::oneshot;
use crate::time::sleep;
use crate::timer::Clock;

pub fn t_panic_abort(rep: &mut Report) {
    let rt = Runtime::new(4);
    let before = rt.executed().iter().sum::<u64>();
    let bad: Vec<_> = (0..8)
        .map(|i| rt.spawn(async move { if i >= 0 { panic!("boom {i}") } else { i } }))
        .collect();
    let res = rt.block_on(async move {
        let mut r = Vec::new();
        for h in bad {
            r.push(h.await);
        }
        r
    });
    for (i, r) in res.iter().enumerate() {
        assert_eq!(r, &Err(JoinError::Panic(format!("boom {i}"))));
    }
    // workers survived: a fresh batch still completes
    let good = rt.block_on(async {
        let hs: Vec<_> = (0..1000u64)
            .map(|i| {
                spawn(async move {
                    yield_now().await;
                    i
                })
            })
            .collect();
        let mut s = 0;
        for h in hs {
            s += h.await.unwrap();
        }
        s
    });
    assert_eq!(good, 999 * 1000 / 2);
    assert!(rt.executed().iter().sum::<u64>() > before);
    // abort: a task blocked forever is cancelled and its destructors run
    let drops = Arc::new(AtomicUsize::new(0));
    let d = drops.clone();
    let (tx, rx) = oneshot::<()>();
    let h = rt.spawn(async move {
        let _g = DropGuard(d);
        let _ = rx.await; // pending until aborted
        1
    });
    rt.block_on(async {
        sleep(Duration::from_millis(10)).await;
        h.abort();
        assert_eq!(h.await, Err(JoinError::Cancelled));
    });
    assert_eq!(drops.load(SeqCst), 1);
    assert!(
        tx.send(()).is_err(),
        "receiver dropped with the aborted task"
    );
    // aborting a finished task is a no-op; dropping a JoinHandle detaches (task keeps running)
    let done = Arc::new(AtomicBool::new(false));
    let d2 = done.clone();
    drop(rt.spawn(async move {
        sleep(Duration::from_millis(5)).await;
        d2.store(true, SeqCst);
    }));
    rt.block_on(async { sleep(Duration::from_millis(60)).await });
    assert!(done.load(SeqCst), "detached task still ran");
    rep.add(
        "panic + abort",
        "8 panics -> Err(Panic), workers alive; abort -> Cancelled + Drop ran; detach works".into(),
    );
}

pub fn t_join_after_cleanup(rep: &mut Report) {
    for finishes in [true, false] {
        let rt = LocalRuntime::new(Clock::manual());
        let gone = Arc::new(AtomicBool::new(false));
        let g = gone.clone();
        let mut h = rt.spawn(Probe {
            ready: finishes,
            on_drop: move || g.store(true, SeqCst),
        });
        // 0 = not woken, 1 = woken while the future still existed, 2 = woken after it was destroyed
        let seen = Arc::new(AtomicU8::new(0));
        let (s, g) = (seen.clone(), gone.clone());
        let waker = on_wake(move || s.store(1 + g.load(SeqCst) as u8, SeqCst));
        assert!(poll_with(&mut h, &waker).is_pending());
        rt.run_until_stalled();
        if !finishes {
            h.abort();
            rt.run_until_stalled();
        }
        assert_eq!(
            seen.load(SeqCst),
            2,
            "the joiner was told before the future was destroyed"
        );
    }
    rep.add(
        "join after cleanup",
        "finished and aborted: destroyed, then the joiner is woken".into(),
    );
}

/// An output whose destructor panics.
pub(super) struct BoomOnDrop;
impl Drop for BoomOnDrop {
    fn drop(&mut self) {
        panic!("boom in a destructor");
    }
}

pub fn t_panicking_destructors(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::manual());
    let boom = || panic!("boom in a destructor");
    let finished = rt.spawn(Probe {
        ready: true,
        on_drop: boom,
    });
    let aborted = rt.spawn(Probe {
        ready: false,
        on_drop: boom,
    });
    let unwakeable = rt.spawn(Probe {
        ready: false,
        on_drop: boom,
    });
    drop(rt.spawn(async { BoomOnDrop })); // nobody takes this output
    aborted.abort();
    let payload = rt.spawn(async { std::panic::panic_any(BoomOnDrop) });
    let escaped = catch_unwind(AssertUnwindSafe(|| rt.run_until_stalled()));
    assert!(escaped.is_ok(), "a destructor's panic reached the executor");
    let want = Err(JoinError::Panic("boom in a destructor".into()));
    for h in [finished, aborted, unwakeable] {
        assert!(h.is_finished());
        assert_eq!(rt.block_on(h), want);
    }
    assert!(matches!(rt.block_on(payload), Err(JoinError::Panic(_))));
    rep.add(
        "panicking destructors",
        "caught on finish, abort, free, unread output and panic payload".into(),
    );
}

/// Spawns another task from its destructor.
struct SpawnOnDrop(Arc<AtomicUsize>);
impl Drop for SpawnOnDrop {
    fn drop(&mut self) {
        let inner = DropGuard(self.0.clone());
        drop(spawn(async move {
            let _g = inner;
            std::future::pending::<()>().await;
        }));
    }
}

fn check_shutdown_of(spawner: Handle, shut_down: impl FnOnce()) {
    let drops = Arc::new(AtomicUsize::new(0));
    let (started_tx, started) = std::sync::mpsc::channel();
    let (tx, rx) = oneshot::<()>(); // the check keeps the sender: someone else still holds this task's waker
    let (g, child) = (DropGuard(drops.clone()), SpawnOnDrop(drops.clone()));
    let mut waiting = spawner.spawn(async move {
        let _held = (g, child);
        started_tx.send(()).unwrap();
        let _ = rx.await;
    });
    let g = DropGuard(drops.clone());
    let mut sleeping = spawner.spawn(async move {
        let _g = g;
        sleep(Duration::from_secs(3600)).await;
    });
    let g = DropGuard(drops.clone());
    let mut spinning = spawner.spawn(async move {
        let _g = g;
        loop {
            yield_now().await;
        }
    });
    // on a local executor nothing has run yet, and `shut_down` first lets it run
    shut_down();
    let _ = started.try_recv();
    // three guards, and the child that a destructor spawned during the shutdown
    assert_eq!(drops.load(SeqCst), 4, "a future survived the shutdown");
    let (_, w) = counting_waker();
    for h in [&mut waiting, &mut sleeping, &mut spinning] {
        assert_eq!(poll_with(h, &w), Poll::Ready(Err(JoinError::Cancelled)));
    }
    let g = DropGuard(drops.clone());
    let mut late = spawner.spawn(async move {
        let _g = g;
        unreachable!("polled after shutdown");
    });
    assert_eq!(
        drops.load(SeqCst),
        5,
        "a task spawned after shutdown was kept"
    );
    assert_eq!(
        poll_with(&mut late, &w),
        Poll::Ready(Err::<(), _>(JoinError::Cancelled))
    );
    assert!(tx.send(()).is_err());
}

pub fn t_shutdown_strands_nothing(rep: &mut Report) {
    within("shutdown of a runtime with threads", || {
        let rt = Runtime::new(2);
        check_shutdown_of(rt.handle.clone(), move || drop(rt));
    });
    within("shutdown of a local runtime", || {
        let rt = LocalRuntime::new(Clock::manual());
        check_shutdown_of(rt.handle.clone(), move || {
            rt.run_until_stalled_once();
            drop(rt);
        });
    });
    // a handle alone does not keep a task alive that nobody can wake
    let rt = LocalRuntime::new(Clock::manual());
    let drops = Arc::new(AtomicUsize::new(0));
    let g = DropGuard(drops.clone());
    let h = rt.spawn(async move {
        let _g = g;
        std::future::pending::<()>().await;
    });
    rt.run_until_stalled();
    assert_eq!(
        drops.load(SeqCst),
        1,
        "an unwakeable task was kept by its handle"
    );
    assert_eq!(rt.block_on(h), Err(JoinError::Cancelled));
    rep.add(
        "shutdown",
        "waiting, sleeping, yielding and late tasks destroyed; handles say Cancelled".into(),
    );
}

pub fn t_shutdown(rep: &mut Report) {
    // tasks queued from outside with a busy runtime, then an immediate drop: threads must all be joined
    let before = LIVE_THREADS.load(SeqCst);
    {
        let rt = Runtime::new(4);
        assert_eq!(
            LIVE_THREADS.load(SeqCst),
            before + 4 + 2,
            "4 workers + timer + reactor"
        );
        let counter = Arc::new(AtomicUsize::new(0));
        for _ in 0..1000 {
            let c = counter.clone();
            rt.spawn(async move {
                yield_now().await;
                c.fetch_add(1, SeqCst);
            });
        }
        drop(rt);
        // some ran; `Runtime::drop` destroyed the rest (the live-task count at the end of main proves it)
        assert!(counter.load(SeqCst) <= 1000);
    }
    assert_eq!(LIVE_THREADS.load(SeqCst), before, "leaked runtime threads");
    rep.add(
        "clean shutdown",
        "all worker/timer/reactor threads joined after drop".into(),
    );
}
