//! Checks of time: firing order on a manual clock, no early timers on a real one, timeout and select
//! cancellation, dropped sleeps, and a yield loop that must not starve the timer.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize};
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::checks::{DropGuard, Report, counting_waker, poll_with, within};
use crate::combinators::{Either, select2, yield_now};
use crate::context::{enter, spawn};
use crate::join::spawn_on;
use crate::local::LocalRuntime;
use crate::multi_thread::Runtime;
use crate::time::{Elapsed, interval, sleep, timeout};
use crate::timer::Clock;

pub fn t_timers_manual(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::manual());
    let order = Arc::new(Mutex::new(Vec::new()));
    for i in 0..1000u64 {
        let d = (i * 7919) % 1000 + 1; // a permutation of 1..=1000 ms
        let order = order.clone();
        rt.spawn(async move {
            sleep(Duration::from_millis(d)).await;
            order.lock().push(d);
        });
    }
    rt.run_until_stalled();
    assert!(
        order.lock().is_empty(),
        "nothing may fire before the clock moves"
    );
    rt.advance(Duration::from_millis(499));
    rt.run_until_stalled();
    assert_eq!(order.lock().len(), 499);
    rt.advance(Duration::from_millis(1));
    rt.run_until_stalled();
    assert_eq!(
        order.lock().len(),
        500,
        "exactly the timers with deadline <= now fire"
    );
    rt.advance(Duration::from_millis(500));
    rt.run_until_stalled();
    let o = order.lock().clone();
    assert_eq!(
        o,
        (1..=1000).collect::<Vec<_>>(),
        "timers fire in deadline order"
    );
    // timeout on the manual clock: 50 ms deadline, checked at 49 and 50
    let flag = Arc::new(AtomicU8::new(0));
    let f2 = flag.clone();
    rt.spawn(async move {
        let r = timeout(Duration::from_millis(50), std::future::pending::<()>()).await;
        f2.store(if r == Err(Elapsed) { 2 } else { 1 }, SeqCst);
    });
    rt.run_until_stalled();
    rt.advance(Duration::from_millis(49));
    rt.run_until_stalled();
    assert_eq!(flag.load(SeqCst), 0, "not early");
    rt.advance(Duration::from_millis(1));
    rt.run_until_stalled();
    assert_eq!(flag.load(SeqCst), 2, "fires exactly at the deadline");
    // interval: immediate first tick, then every 10 ms
    let ticks = Arc::new(AtomicUsize::new(0));
    let t2 = ticks.clone();
    let h = rt.spawn(async move {
        let mut iv = interval(Duration::from_millis(10));
        loop {
            iv.tick().await;
            t2.fetch_add(1, SeqCst);
        }
    });
    rt.run_until_stalled();
    assert_eq!(ticks.load(SeqCst), 1);
    rt.advance(Duration::from_millis(35));
    rt.run_until_stalled();
    assert_eq!(ticks.load(SeqCst), 4, "ticks at 0, 10, 20, 30");
    h.abort();
    rt.run_until_stalled();
    assert!(h.is_finished());
    assert_eq!(rt.timer.fire_due(), 0);
    rep.add(
        "timers (manual clock)",
        "1000 fire in deadline order, none early; timeout/interval exact".into(),
    );
}

pub fn t_timers_real(rep: &mut Report) {
    let rt = Runtime::new(4);
    let t0 = Instant::now();
    let hs: Vec<_> = (0..1000u64)
        .map(|i| {
            let d = Duration::from_micros(1000 + ((i * 7919) % 1000) * 60); // 1 ms .. 61 ms
            spawn_on(&rt.handle.sched, async move {
                let started = Instant::now();
                sleep(d).await;
                let waited = started.elapsed();
                (waited >= d, t0.elapsed() >= d)
            })
        })
        .collect();
    let res = rt.block_on(async move {
        let mut v = Vec::new();
        for h in hs {
            v.push(h.await.unwrap());
        }
        v
    });
    assert!(res.iter().all(|&(a, b)| a && b), "a timer fired early");
    // sleep(0) and past deadlines complete immediately; a cancelled sleep leaves the timer at once
    rt.block_on(async {
        sleep(Duration::ZERO).await;
        for _ in 0..100 {
            let _ = timeout(Duration::from_micros(10), sleep(Duration::from_secs(60))).await;
        }
    });
    rep.add(
        "timers (real clock)",
        format!(
            "1000 sleeps 1-61 ms, none early, done in {:.0} ms",
            t0.elapsed().as_secs_f64() * 1e3
        ),
    );
}

pub fn t_timeout_cancel(rep: &mut Report) {
    let rt = Runtime::new(2);
    let drops = Arc::new(AtomicUsize::new(0));
    let d = drops.clone();
    let r = rt.block_on(async move {
        timeout(Duration::from_millis(20), async move {
            let _g = DropGuard(d);
            sleep(Duration::from_secs(30)).await; // would block the test for 30 s if not cancelled
            1
        })
        .await
    });
    assert_eq!(r, Err(Elapsed));
    assert_eq!(
        drops.load(SeqCst),
        1,
        "dropping the timed-out future must run its destructors"
    );
    let ok = rt.block_on(async { timeout(Duration::from_secs(5), async { 7 }).await });
    assert_eq!(ok, Ok(7));
    // select2: loser dropped immediately
    let d2 = Arc::new(AtomicUsize::new(0));
    let d3 = d2.clone();
    let r = rt.block_on(select2(
        async {
            sleep(Duration::from_millis(5)).await;
            "fast"
        },
        async move {
            let _g = DropGuard(d3);
            sleep(Duration::from_secs(30)).await;
            "slow"
        },
    ));
    assert_eq!(r, Either::Left("fast"));
    assert_eq!(d2.load(SeqCst), 1);
    rep.add(
        "timeout/select cancel",
        "slow future dropped, guard destructors ran exactly once each".into(),
    );
}

pub fn t_cancelled_timers(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::manual());
    let _g = enter(&rt.handle);
    let (_, w) = counting_waker();
    for i in 1..=1000 {
        let mut s = sleep(Duration::from_secs(i));
        assert!(poll_with(&mut s, &w).is_pending());
    }
    assert_eq!(
        rt.timer.pending(),
        0,
        "cancelled sleeps stayed in the timer"
    );
    let mut forever = sleep(Duration::MAX);
    assert!(poll_with(&mut forever, &w).is_pending());
    assert_eq!(rt.timer.pending(), 1);
    drop(forever);
    assert_eq!(rt.timer.pending(), 0);
    rep.add(
        "cancelled timers",
        "1000 dropped sleeps leave the timer empty".into(),
    );
}

pub fn t_manual_advance_wakes(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::manual());
    {
        let _g = enter(&rt.handle);
        let (woken, w) = counting_waker();
        let mut s = sleep(Duration::from_secs(3600));
        assert!(poll_with(&mut s, &w).is_pending());
        rt.advance(Duration::from_secs(3600));
        assert_eq!(woken.load(SeqCst), 1, "advancing the clock woke nobody");
    }
    within("advance from another thread", || {
        let rt = LocalRuntime::new(Clock::manual());
        let timer = rt.timer.clone();
        let (polled_tx, polled) = std::sync::mpsc::channel();
        let advancer = thread::spawn(move || {
            polled.recv().unwrap();
            timer.advance(Duration::from_secs(3600));
        });
        rt.block_on(async {
            let mut s = sleep(Duration::from_secs(3600));
            poll_fn(|cx| {
                let r = Pin::new(&mut s).poll(cx);
                let _ = polled_tx.send(());
                r
            })
            .await;
        });
        advancer.join().unwrap();
    });
    rep.add(
        "manual clock",
        "advance wakes sleepers, also a block_on on another thread".into(),
    );
}

pub fn t_yielding_cannot_starve_timers(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::Real(Instant::now()));
    let done = Arc::new(AtomicBool::new(false));
    let d = done.clone();
    // gives up after a long while only so that a failure is not a hang
    let spinner = rt.spawn(async move {
        let started = Instant::now();
        while !d.load(SeqCst) {
            if started.elapsed() > Duration::from_secs(10) {
                return false;
            }
            yield_now().await;
        }
        true
    });
    let seen = rt.block_on(async move {
        spawn(async move {
            sleep(Duration::from_millis(1)).await;
            done.store(true, SeqCst);
        });
        spinner.await
    });
    assert_eq!(
        seen,
        Ok(true),
        "a task that keeps yielding kept the timer from firing"
    );
    rep.add(
        "yield loop vs timer",
        "the sleep fired while another task kept yielding".into(),
    );
}
