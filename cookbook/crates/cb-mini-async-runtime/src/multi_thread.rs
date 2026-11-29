//! The multi-threaded, work-stealing executor: a crossbeam deque per worker plus one shared injector.
//!
//! A worker looks in its own deque, then the injector, then steals from the others. Idle workers sleep on a
//! `Condvar` with no timeout. While a worker moves a batch between queues the tasks are in neither, so a worker
//! that takes a task and still sees queued work wakes one more. Dropping the runtime refuses new work, joins the
//! threads, then destroys every future that never finished.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, fence};
use std::thread;
use std::time::Instant;

use crossbeam_deque::{Injector, Steal, Stealer, Worker};
use parking_lot::{Condvar, Mutex};

use crate::context::{Handle, enter, park_block_on};
use crate::counters::spawn_thread;
use crate::join::JoinHandle;
use crate::reactor::Reactor;
use crate::task::{OwnedTasks, Scheduler, Task};
use crate::timer::{Clock, Timer};

pub(crate) struct MtShared {
    injector: Injector<Arc<Task>>,
    stealers: Vec<Stealer<Arc<Task>>>,
    pub(crate) sleepers: AtomicUsize,
    pub(crate) lock: Mutex<()>,
    cv: Condvar,
    shutdown: AtomicBool,
    executed: Vec<AtomicU64>,
    stolen: Vec<AtomicU64>,
    owned: OwnedTasks,
    /// Test hook, `None` outside one check: called while tasks taken from the injector are in neither queue.
    in_transit: Option<Hook>,
}
pub(crate) type Hook = Box<dyn Fn(&MtShared) + Send + Sync>;
struct WorkerCtx {
    shared_id: usize,
    local: Worker<Arc<Task>>,
}
thread_local! { static WORKER: RefCell<Option<WorkerCtx>> = const { RefCell::new(None) }; }

impl MtShared {
    fn id(&self) -> usize {
        self as *const MtShared as usize
    }
    fn wake_one(&self) {
        fence(SeqCst);
        if self.sleepers.load(SeqCst) > 0 {
            let _g = self.lock.lock(); // pairs with the sleeper's recheck-under-lock
            self.cv.notify_one();
        }
    }
    fn has_work(&self) -> bool {
        !self.injector.is_empty() || self.stealers.iter().any(|s| !s.is_empty())
    }
    fn take_injected(&self, local: &Worker<Arc<Task>>) -> Steal<Arc<Task>> {
        let Some(hook) = &self.in_transit else {
            return self.injector.steal_batch_and_pop(local);
        };
        // a batch steal split in two, so a check can act in the gap that every batch steal has
        let held = Worker::new_fifo();
        let first = self.injector.steal_batch_and_pop(&held);
        if !held.is_empty() {
            hook(self);
            while let Some(t) = held.pop() {
                local.push(t);
            }
        }
        first
    }
    fn find_task(&self, idx: usize, tick: u64) -> Option<Arc<Task>> {
        WORKER.with(|w| {
            let w = w.borrow();
            let ctx = w.as_ref().expect("worker ctx");
            let local = &ctx.local;
            if tick.is_multiple_of(61) {
                // fairness: occasionally look at the global queue first so outside spawns cannot starve
                if let Steal::Success(t) = self.injector.steal_batch_and_pop(local) {
                    return Some(t);
                }
            }
            if let Some(t) = local.pop() {
                return Some(t);
            }
            loop {
                let mut retry = false;
                match self.take_injected(local) {
                    Steal::Success(t) => return Some(t),
                    Steal::Retry => retry = true,
                    Steal::Empty => {}
                }
                for (i, s) in self.stealers.iter().enumerate() {
                    if i == idx {
                        continue;
                    }
                    match s.steal_batch_and_pop(local) {
                        Steal::Success(t) => {
                            self.stolen[idx].fetch_add(1, Relaxed);
                            return Some(t);
                        }
                        Steal::Retry => retry = true,
                        Steal::Empty => {}
                    }
                }
                if !retry {
                    return None;
                }
            }
        })
    }
}
impl Scheduler for MtShared {
    fn schedule(&self, task: Arc<Task>) {
        let id = self.id();
        self.owned.push_if_open(task, |task| {
            let leftover = WORKER.with(|w| match w.borrow().as_ref() {
                Some(ctx) if ctx.shared_id == id => {
                    ctx.local.push(task); // own deque: no queue lock
                    None
                }
                _ => Some(task),
            });
            if let Some(t) = leftover {
                self.injector.push(t);
            }
        });
        self.wake_one();
    }
    fn owned(&self) -> &OwnedTasks {
        &self.owned
    }
}

fn worker_main(shared: Arc<MtShared>, idx: usize, local: Worker<Arc<Task>>, handle: Handle) {
    let _enter = enter(&handle);
    WORKER.with(|w| {
        *w.borrow_mut() = Some(WorkerCtx {
            shared_id: shared.id(),
            local,
        })
    });
    let mut tick = 0u64;
    // stop after the poll in progress; `Runtime::drop` destroys whatever is left, queued or waiting
    while !shared.shutdown.load(SeqCst) {
        tick += 1;
        if let Some(task) = shared.find_task(idx, tick) {
            // This worker is about to be busy, perhaps for long. Others may have looked while tasks were being moved
            // (in neither queue) and gone to sleep, so if any work is still queued, wake one of them.
            if shared.has_work() {
                shared.wake_one();
            }
            shared.executed[idx].fetch_add(1, Relaxed);
            task.run();
            continue;
        }
        let mut g = shared.lock.lock();
        shared.sleepers.fetch_add(1, SeqCst);
        fence(SeqCst);
        if shared.has_work() || shared.shutdown.load(SeqCst) {
            shared.sleepers.fetch_sub(1, SeqCst);
            continue;
        }
        // no timeout: a lost wake-up must be fixed, not covered up
        shared.cv.wait(&mut g);
        shared.sleepers.fetch_sub(1, SeqCst);
    }
    WORKER.with(|w| *w.borrow_mut() = None);
}

pub struct Runtime {
    pub(crate) handle: Handle,
    shared: Arc<MtShared>,
    timer: Arc<Timer>,
    pub(crate) reactor: Arc<Reactor>,
    timer_stop: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
}
impl Runtime {
    pub fn new(workers: usize) -> Runtime {
        Self::with_clock(workers, Clock::Real(Instant::now()))
    }
    pub fn with_clock(n: usize, clock: Clock) -> Runtime {
        Self::build(n, clock, None)
    }
    pub(crate) fn build(n: usize, clock: Clock, in_transit: Option<Hook>) -> Runtime {
        let ws: Vec<Worker<Arc<Task>>> = (0..n).map(|_| Worker::new_fifo()).collect(); // FIFO: yield_now goes to the back
        let shared = Arc::new(MtShared {
            injector: Injector::new(),
            stealers: ws.iter().map(|w| w.stealer()).collect(),
            sleepers: AtomicUsize::new(0),
            lock: Mutex::new(()),
            cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
            executed: (0..n).map(|_| AtomicU64::new(0)).collect(),
            stolen: (0..n).map(|_| AtomicU64::new(0)).collect(),
            owned: OwnedTasks::default(),
            in_transit,
        });
        let timer = Timer::new(clock);
        let (reactor, poll) = Reactor::new().expect("reactor");
        let handle = Handle {
            sched: shared.clone(),
            timer: timer.clone(),
            reactor: Some(reactor.clone()),
        };
        let mut threads = Vec::new();
        for (i, w) in ws.into_iter().enumerate() {
            let (s, h) = (shared.clone(), handle.clone());
            threads.push(spawn_thread(format!("mini-worker-{i}"), move || {
                worker_main(s, i, w, h)
            }));
        }
        let timer_stop = Arc::new(AtomicBool::new(false));
        {
            let (t, stop) = (timer.clone(), timer_stop.clone());
            threads.push(spawn_thread("mini-timer".into(), move || {
                t.run_driver(&stop)
            }));
        }
        {
            let r = reactor.clone();
            threads.push(spawn_thread("mini-reactor".into(), move || r.run(poll)));
        }
        Runtime {
            handle,
            shared,
            timer,
            reactor,
            timer_stop,
            threads,
        }
    }
    pub fn spawn<F>(&self, f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle.spawn(f)
    }
    pub fn block_on<F: Future>(&self, f: F) -> F::Output {
        park_block_on(&self.handle, f)
    }
    pub fn executed(&self) -> Vec<u64> {
        self.shared
            .executed
            .iter()
            .map(|c| c.load(Relaxed))
            .collect()
    }
    pub fn stolen(&self) -> u64 {
        self.shared.stolen.iter().map(|c| c.load(Relaxed)).sum()
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.shared.owned.close(); // from here on nothing is queued, and a spawn is cancelled at once
        self.shared.shutdown.store(true, SeqCst);
        {
            let _g = self.shared.lock.lock();
            self.shared.cv.notify_all();
        }
        self.timer_stop.store(true, SeqCst);
        {
            let _g = self.timer.inner.lock();
            self.timer.cv.notify_all();
        }
        self.reactor.shutdown.store(true, SeqCst);
        let _ = self.reactor.waker.wake();
        for t in self.threads.drain(..) {
            t.join().expect("runtime thread panicked");
        }
        // no thread runs tasks now, so every remaining future can be destroyed here, with the runtime current
        let _current = enter(&self.handle);
        self.shared.owned.cancel_all();
        // queued references would keep each task and the scheduler pointing at each other
        let queues = std::iter::once(None).chain(self.shared.stealers.iter().map(Some));
        for queue in queues {
            loop {
                match queue.map_or_else(|| self.shared.injector.steal(), |s| s.steal()) {
                    Steal::Success(t) => drop(t),
                    Steal::Retry => {}
                    Steal::Empty => break,
                }
            }
        }
        self.timer.clear();
    }
}
