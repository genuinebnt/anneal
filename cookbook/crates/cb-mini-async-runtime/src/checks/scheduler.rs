//! Checks of the schedulers: many tiny tasks, work stealing, racing wakes, fairness, the batch-move wake-up
//! and the two memory-order checks (which can only fail under Miri's weak memory).

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::checks::{Report, spin_for, within};
use crate::combinators::{join_all, yield_now};
use crate::context::{park_block_on, spawn};
use crate::counters::{POLL_VIOLATIONS, TOTAL_POLLS};
use crate::join::spawn_on;
use crate::local::{LocalQueue, LocalRuntime};
use crate::multi_thread::{Hook, MtShared, Runtime};
use crate::task::Scheduler;
use crate::time::timeout;
use crate::timer::Clock;

pub fn t_100k_tasks(rep: &mut Report) {
    const N: usize = 100_000;
    let rt = Runtime::new(4);
    let hits: Arc<Vec<AtomicU8>> = Arc::new((0..N).map(|_| AtomicU8::new(0)).collect());
    let t0 = Instant::now();
    let handles: Vec<_> = (0..N)
        .map(|i| {
            let hits = hits.clone();
            rt.spawn(async move {
                hits[i].fetch_add(1, SeqCst);
                i
            })
        })
        .collect();
    let sum = rt.block_on(async move {
        let mut s = 0usize;
        for h in handles {
            s += h.await.unwrap();
        }
        s
    });
    let dt = t0.elapsed();
    assert_eq!(sum, N * (N - 1) / 2);
    assert!(
        hits.iter().all(|h| h.load(SeqCst) == 1),
        "every task must run exactly once"
    );
    let ex = rt.executed();
    assert_eq!(ex.iter().sum::<u64>(), N as u64, "one poll per tiny task");
    println!("  100k tasks: {:?}  per-worker polls {:?}", dt, ex);
    rep.add(
        "100k tiny tasks",
        format!(
            "each ran exactly once, {:.1} ms, workers {:?}",
            dt.as_secs_f64() * 1e3,
            ex
        ),
    );
}

pub fn t_work_stealing(rep: &mut Report) {
    let rt = Runtime::new(4);
    let ids = rt.block_on(async {
        // the root task runs on ONE worker, so its 256 children land in that worker's local deque: the others must steal
        let hs: Vec<_> = (0..256)
            .map(|_| {
                spawn(async {
                    spin_for(Duration::from_micros(300));
                    thread::current().id()
                })
            })
            .collect();
        let mut ids = Vec::new();
        for h in hs {
            ids.push(h.await.unwrap());
        }
        ids
    });
    let distinct: std::collections::HashSet<_> = ids.iter().collect();
    let ex = rt.executed();
    let busy = ex.iter().filter(|&&c| c > 0).count();
    println!(
        "  work stealing: per-worker polls {:?}, steals {}, distinct threads {}",
        ex,
        rt.stolen(),
        distinct.len()
    );
    if thread::available_parallelism().map_or(1, |n| n.get()) > 1 {
        assert!(
            busy > 1 && distinct.len() > 1,
            "work must be spread over several workers"
        );
        assert!(
            rt.stolen() > 0,
            "children sit in one local deque, so others must have stolen"
        );
    }
    rep.add(
        "work stealing",
        format!(
            "polls/worker {:?}, steals {}, {} threads ran tasks",
            ex,
            rt.stolen(),
            distinct.len()
        ),
    );
}

struct Gate {
    count: AtomicUsize,
    waker: Mutex<Option<Waker>>,
}
struct WaitFor(Arc<Gate>, usize);
impl Future for WaitFor {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0.count.load(SeqCst) >= self.1 {
            return Poll::Ready(());
        }
        *self.0.waker.lock() = Some(cx.waker().clone());
        if self.0.count.load(SeqCst) >= self.1 {
            Poll::Ready(())
        } else {
            Poll::Pending
        } // register, THEN recheck
    }
}
pub fn t_wake_hazards(rep: &mut Report) {
    let rt = Runtime::new(4);
    let rounds = 300;
    let before = TOTAL_POLLS.load(Relaxed);
    let (total_wakes, ok) = rt.block_on(async {
        let wakes = Arc::new(AtomicUsize::new(0));
        let mut hs = Vec::new();
        for _ in 0..rounds {
            let gate = Arc::new(Gate {
                count: AtomicUsize::new(0),
                waker: Mutex::new(None),
            });
            let n = 300;
            for _ in 0..3 {
                let (g, w) = (gate.clone(), wakes.clone());
                // external threads hammer wake() concurrently with the task being polled, running, and going idle
                thread::spawn(move || {
                    for _ in 0..n / 3 {
                        g.count.fetch_add(1, SeqCst);
                        let wk = g.waker.lock().clone();
                        if let Some(wk) = wk {
                            w.fetch_add(1, Relaxed);
                            wk.wake();
                        }
                    }
                });
            }
            hs.push(spawn(WaitFor(gate, n)));
        }
        // a lost wakeup would hang forever; the timeout (our own!) turns that into a test failure
        let r = timeout(Duration::from_secs(20), join_all(hs)).await;
        (
            wakes.load(Relaxed),
            r.map(|v| v.into_iter().all(|x| x.is_ok())),
        )
    });
    assert_eq!(ok, Ok(true), "lost wakeup: a task never completed");
    let polls = TOTAL_POLLS.load(Relaxed) - before;
    assert_eq!(
        POLL_VIOLATIONS.load(SeqCst),
        0,
        "a task was polled by two threads at once"
    );
    rep.add(
        "wake hazards",
        format!(
            "{rounds} hammered tasks done, {total_wakes} wakes -> {polls} polls, 0 concurrent polls"
        ),
    );
}

pub fn t_yield_order(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::Real(Instant::now()));
    let log = Arc::new(Mutex::new(Vec::new()));
    let hs: Vec<_> = (0..3usize)
        .map(|id| {
            let log = log.clone();
            rt.spawn(async move {
                for _ in 0..3 {
                    log.lock().push(id);
                    yield_now().await;
                }
            })
        })
        .collect();
    rt.block_on(async {
        for h in hs {
            h.await.unwrap();
        }
    });
    let got = log.lock().clone();
    assert_eq!(
        got,
        vec![0, 1, 2, 0, 1, 2, 0, 1, 2],
        "yield_now must round-robin"
    );
    rep.add("yield_now fairness", format!("round-robin order {:?}", got));
}

/// While worker X moves a batch from the injector, the other tasks are in no queue. The hook makes worker Y look exactly
/// then and go to sleep. X then runs a task that blocks until another of the batch has run.
pub fn t_batch_wake(rep: &mut Report) {
    within("batch wake-up", || {
        let (release_y, y_released) = std::sync::mpsc::channel::<()>();
        let release_y = Mutex::new(release_y);
        let armed = Arc::new(AtomicBool::new(false));
        let a = armed.clone();
        let hook: Hook = Box::new(move |shared: &MtShared| {
            if !a.swap(false, SeqCst) {
                return;
            }
            release_y.lock().send(()).unwrap();
            // Y counts itself under the lock and releases it only by waiting, so seeing 1 while holding it means asleep
            loop {
                let _g = shared.lock.lock();
                if shared.sleepers.load(SeqCst) == 1 {
                    break;
                }
                drop(_g);
                thread::yield_now();
            }
        });
        let rt = Runtime::build(2, Clock::Real(Instant::now()), Some(hook));
        // keep both workers busy while the batch is put into the injector
        let (started_tx, started) = std::sync::mpsc::channel();
        let (release_x, x_released) = std::sync::mpsc::channel::<()>();
        let blockers: Vec<_> = [x_released, y_released]
            .into_iter()
            .map(|wait| {
                let started = started_tx.clone();
                rt.spawn(async move {
                    started.send(()).unwrap();
                    wait.recv().unwrap();
                })
            })
            .collect();
        started.recv().unwrap();
        started.recv().unwrap();
        const OTHERS: usize = 7;
        let (ran_tx, ran) = std::sync::mpsc::channel();
        // its thread stays blocked until the rest of the batch has run, which needs the other worker
        let first = rt.spawn(async move {
            (0..OTHERS).all(|_| ran.recv_timeout(Duration::from_secs(5)).is_ok())
        });
        for _ in 0..OTHERS {
            let ran = ran_tx.clone();
            rt.spawn(async move {
                let _ = ran.send(());
            });
        }
        armed.store(true, SeqCst);
        release_x.send(()).unwrap();
        let all_ran = rt.block_on(first);
        assert!(
            !armed.load(SeqCst),
            "no batch was moved, so the check tested nothing"
        );
        assert_eq!(
            all_ran,
            Ok(true),
            "a worker slept while tasks of a moved batch were waiting"
        );
        for b in blockers {
            assert_eq!(rt.block_on(b), Ok(()));
        }
    });
    rep.add(
        "batch wake-up",
        "a worker that slept during a batch move is woken again".into(),
    );
}

/// Needs a model of weak memory to be able to fail: run with Miri. A waker publishes data with a relaxed store and then
/// wakes; the poll that follows the wake must see it. Natively this only checks that nothing is stuck.
pub fn t_wake_publishes(rep: &mut Report) {
    const N: usize = if cfg!(miri) { 2000 } else { 200 };
    let queue = Arc::new(LocalQueue::new());
    let sched: Arc<dyn Scheduler> = queue.clone();
    let run_all = || {
        loop {
            let t = queue.q.lock().pop_front();
            match t {
                Some(t) => t.run(),
                None => break,
            }
        }
    };
    let mut lost = 0;
    for _ in 0..N {
        let data = Arc::new(AtomicUsize::new(0));
        let d = data.clone();
        let handle = spawn_on(
            &sched,
            poll_fn(move |_| match d.load(Relaxed) {
                1 => Poll::Ready(()),
                _ => Poll::Pending,
            }),
        );
        // hold a waker so that the pending task stays alive, then race its wake against the first run
        let task = handle.task.upgrade().expect("queued");
        let waker = Waker::from(task);
        let publisher = thread::spawn(move || {
            data.store(1, Relaxed);
            waker.wake_by_ref();
            waker
        });
        run_all();
        let waker = publisher.join().unwrap();
        run_all();
        if !handle.is_finished() {
            lost += 1;
        }
        drop(waker);
    }
    assert_eq!(
        lost, 0,
        "wakes whose data the following poll did not see, out of {N}"
    );
    rep.add(
        "wake publishes",
        format!("{N} racing wakes of a queued or running task, none lost"),
    );
}

/// The same for `block_on` with two wakers: it must see what BOTH published. A loss shows as a deadlock under Miri.
pub fn t_root_wake_publishes(rep: &mut Report) {
    const N: usize = if cfg!(miri) { 500 } else { 100 };
    let local = LocalRuntime::new(Clock::manual());
    for round in 0..N {
        let flags = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let mut threads = Vec::new();
        let f = flags.clone();
        let root = poll_fn(|cx| {
            if threads.is_empty() {
                for i in 0..2 {
                    let (f, w) = (f.clone(), cx.waker().clone());
                    threads.push(thread::spawn(move || {
                        f[i].store(1, Relaxed);
                        w.wake();
                    }));
                }
            }
            if f.iter().all(|x| x.load(Relaxed) == 1) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        if round % 2 == 0 {
            park_block_on(&local.handle, root);
        } else {
            local.block_on(root);
        }
        for t in threads {
            t.join().unwrap();
        }
    }
    rep.add(
        "root wake publishes",
        format!("{N} block_on calls saw both wakers' data"),
    );
}
