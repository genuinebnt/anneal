//! A small async executor, a task that starves it, and two repairs.
//!
//! Async tasks are cooperative: a task runs until it returns `Pending`, and nothing interrupts it. An operating-system thread is
//! preempted by the kernel every few milliseconds. An executor worker is a thread running tasks one at a time, so a task
//! that blocks the worker (a `thread::sleep`, a slow disk read, a long computation) holds every other task on that worker
//! hostage for as long as it runs.
//!
//! The executor here has `workers` threads and one shared queue. A **ticker** task does nothing but `yield_now` in a loop,
//! and records the gap between consecutive polls. When the worker is free that gap is microseconds. When a hog holds the
//! worker, the gap is the length of the hog's poll.
//!
//! Hogs: [`Hog::Blocking`] sleeps in `poll` (a stand-in for a blocking call), [`Hog::CpuNoYield`] computes in `poll` for the
//! same time, [`Hog::CpuBudget`] computes in slices and yields between them, and [`Hog::OffThread`] runs the blocking call on a
//! thread of its own and awaits its completion, as `spawn_blocking` does.

use perf_measure::histogram::Histogram;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

type BoxFut = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Queue {
    tasks: Mutex<VecDeque<Arc<Task>>>,
    ready: Condvar,
    live: AtomicUsize,
}

struct Task {
    fut: Mutex<Option<BoxFut>>,
    queue: Arc<Queue>,
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        let q = self.queue.clone();
        q.tasks.lock().unwrap().push_back(self);
        q.ready.notify_one();
    }
}

pub struct Executor {
    queue: Arc<Queue>,
}

impl Default for Executor {
    fn default() -> Self {
        Self::new()
    }
}

impl Executor {
    pub fn new() -> Executor {
        Executor { queue: Arc::new(Queue { tasks: Mutex::new(VecDeque::new()), ready: Condvar::new(), live: AtomicUsize::new(0) }) }
    }

    pub fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) {
        self.queue.live.fetch_add(1, Ordering::SeqCst);
        let t = Arc::new(Task { fut: Mutex::new(Some(Box::pin(f))), queue: self.queue.clone() });
        self.queue.tasks.lock().unwrap().push_back(t);
        self.queue.ready.notify_one();
    }

    /// Runs `workers` threads until every spawned task has finished.
    pub fn run(&self, workers: usize) {
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| self.worker());
            }
        });
    }

    fn worker(&self) {
        let q = &self.queue;
        loop {
            let task = {
                let mut tasks = q.tasks.lock().unwrap();
                loop {
                    if let Some(t) = tasks.pop_front() {
                        break t;
                    }
                    if q.live.load(Ordering::SeqCst) == 0 {
                        return;
                    }
                    let (g, _) = q.ready.wait_timeout(tasks, Duration::from_millis(5)).unwrap();
                    tasks = g;
                }
            };
            let waker = Waker::from(task.clone());
            let mut cx = Context::from_waker(&waker);
            let mut slot = task.fut.lock().unwrap();
            if let Some(mut fut) = slot.take() {
                match fut.as_mut().poll(&mut cx) {
                    Poll::Pending => *slot = Some(fut),
                    Poll::Ready(()) => {
                        q.live.fetch_sub(1, Ordering::SeqCst);
                        q.ready.notify_all();
                    }
                }
            }
        }
    }
}

/// Returns `Pending` once, after waking itself, so every other ready task gets a turn.
pub fn yield_now() -> impl Future<Output = ()> {
    struct Yield(bool);
    impl Future for Yield {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if self.0 {
                Poll::Ready(())
            } else {
                self.0 = true;
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        }
    }
    Yield(false)
}

/// Runs `f` on a new thread and completes when it returns. The waiting task is not holding a worker.
pub fn spawn_blocking(f: impl FnOnce() + Send + 'static) -> impl Future<Output = ()> {
    struct Shared {
        done: bool,
        waker: Option<Waker>,
    }
    struct Join(Arc<Mutex<Shared>>);
    impl Future for Join {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            let mut s = self.0.lock().unwrap();
            if s.done {
                Poll::Ready(())
            } else {
                s.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
    let shared = Arc::new(Mutex::new(Shared { done: false, waker: None }));
    let s2 = shared.clone();
    std::thread::spawn(move || {
        f();
        let mut s = s2.lock().unwrap();
        s.done = true;
        if let Some(w) = s.waker.take() {
            w.wake();
        }
    });
    Join(shared)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hog {
    None,
    Blocking,
    CpuNoYield,
    CpuBudget,
    OffThread,
}

fn spin_for(d: Duration) {
    let t0 = Instant::now();
    while t0.elapsed() < d {
        std::hint::spin_loop();
    }
}

pub struct Report {
    pub ticks: u64,
    pub p50_us: f64,
    pub p99_us: f64,
    pub max_us: f64,
    /// How many hog "units of work" finished: a repair must not simply stop the hog.
    pub hog_work_done: u64,
}

/// One ticker and `hogs` hog tasks on `workers` workers, for `run_for`. Each hog repeats a `slice` of work.
pub fn starve(workers: usize, hogs: usize, hog: Hog, slice: Duration, run_for: Duration) -> Report {
    let ex = Executor::new();
    let stop = Arc::new(AtomicBool::new(false));
    let hist = Arc::new(Mutex::new(Histogram::new()));
    let work_done = Arc::new(AtomicUsize::new(0));
    {
        let (stop, hist) = (stop.clone(), hist.clone());
        ex.spawn(async move {
            let mut last = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                yield_now().await;
                let now = Instant::now();
                hist.lock().unwrap().record(now.duration_since(last).as_nanos() as u64);
                last = now;
            }
        });
    }
    if hog != Hog::None {
        for _ in 0..hogs {
            let (stop, work_done) = (stop.clone(), work_done.clone());
            ex.spawn(async move {
                while !stop.load(Ordering::Relaxed) {
                    match hog {
                        // One request handled per turn, then an honest `.await` for the next: the hog is a normal task
                        // whose single poll is too long, not one that never returns.
                        Hog::Blocking => {
                            std::thread::sleep(slice);
                            yield_now().await;
                        }
                        Hog::CpuNoYield => {
                            spin_for(slice);
                            yield_now().await;
                        }
                        Hog::CpuBudget => {
                            // The same work in 50 microsecond pieces, yielding after each.
                            let pieces = (slice.as_micros() / 50).max(1);
                            for _ in 0..pieces {
                                spin_for(Duration::from_micros(50));
                                yield_now().await;
                            }
                        }
                        Hog::OffThread => spawn_blocking(move || std::thread::sleep(slice)).await,
                        Hog::None => unreachable!(),
                    }
                    work_done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    }
    let stopper = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(run_for);
            stop.store(true, Ordering::Relaxed);
        })
    };
    ex.run(workers);
    stopper.join().unwrap();
    let h = hist.lock().unwrap();
    Report {
        ticks: h.len(),
        p50_us: h.quantile(0.5) as f64 / 1e3,
        p99_us: h.quantile(0.99) as f64 / 1e3,
        max_us: h.max() as f64 / 1e3,
        hog_work_done: work_done.load(Ordering::Relaxed) as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn the_executor_runs_every_task_to_completion() {
        let ex = Executor::new();
        let n = Arc::new(AtomicUsize::new(0));
        for _ in 0..500 {
            let n = n.clone();
            ex.spawn(async move {
                for _ in 0..5 {
                    yield_now().await;
                }
                n.fetch_add(1, Ordering::SeqCst);
            });
        }
        ex.run(3);
        assert_eq!(n.load(Ordering::SeqCst), 500);
    }

    #[test]
    fn spawn_blocking_wakes_the_task_when_the_thread_finishes() {
        let ex = Executor::new();
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        ex.spawn(async move {
            spawn_blocking(|| std::thread::sleep(MS(20))).await;
            d.store(true, Ordering::SeqCst);
        });
        ex.run(1);
        assert!(done.load(Ordering::SeqCst));
    }

    #[test]
    fn without_a_hog_the_ticker_runs_far_more_often_than_with_one_that_blocks() {
        let free = starve(1, 1, Hog::None, MS(5), MS(200));
        let held = starve(1, 1, Hog::Blocking, MS(5), MS(200));
        assert!(free.ticks > 100 * held.ticks.max(1), "{} vs {}", free.ticks, held.ticks);
        assert!(held.max_us >= 4_000.0, "a 5 ms block should show as a gap of about 5 ms, got {} us", held.max_us);
    }

    #[test]
    fn a_budgeted_hog_and_an_off_thread_hog_both_leave_the_ticker_responsive_and_still_do_their_work() {
        let budget = starve(1, 1, Hog::CpuBudget, MS(5), MS(300));
        let off = starve(1, 1, Hog::OffThread, MS(5), MS(300));
        for (name, r) in [("budget", &budget), ("off-thread", &off)] {
            assert!(r.p99_us < 2_000.0, "{name}: p99 {} us", r.p99_us);
            assert!(r.hog_work_done > 10, "{name}: the hog did {} units", r.hog_work_done);
        }
    }

    #[test]
    fn more_workers_than_hogs_keeps_the_ticker_alive() {
        let r = starve(2, 1, Hog::Blocking, MS(5), MS(300));
        assert!(r.p99_us < 2_000.0, "p99 {} us", r.p99_us);
    }
}
