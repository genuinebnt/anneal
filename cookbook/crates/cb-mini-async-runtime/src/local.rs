//! The single-threaded executor: one `VecDeque` of tasks, driven by `block_on` or `run_until_stalled`. With a manual
//! clock, a test moves time itself and nothing sleeps.

use std::collections::VecDeque;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

use crate::context::{Handle, enter};
use crate::join::JoinHandle;
use crate::task::{OwnedTasks, Scheduler, Task};
use crate::timer::{Clock, Timer};

pub(crate) struct LocalQueue {
    pub(crate) q: Mutex<VecDeque<Arc<Task>>>,
    cv: Condvar,
    root: AtomicBool,
    owned: OwnedTasks,
}
impl LocalQueue {
    pub(crate) fn new() -> LocalQueue {
        LocalQueue {
            q: Mutex::new(VecDeque::new()),
            cv: Condvar::new(),
            root: AtomicBool::new(false),
            owned: OwnedTasks::default(),
        }
    }
}
impl Scheduler for LocalQueue {
    fn schedule(&self, task: Arc<Task>) {
        self.owned
            .push_if_open(task, |t| self.q.lock().push_back(t));
        self.cv.notify_one();
    }
    fn owned(&self) -> &OwnedTasks {
        &self.owned
    }
}
struct LocalRootWake(Arc<LocalQueue>);
impl Wake for LocalRootWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.root.swap(true, SeqCst); // a swap for the same reason as in ParkWake
        let _g = self.0.q.lock(); // take the lock so the waiter cannot miss the notify between check and wait
        self.0.cv.notify_one();
    }
}

pub struct LocalRuntime {
    pub(crate) handle: Handle,
    queue: Arc<LocalQueue>,
    pub(crate) timer: Arc<Timer>,
}
impl LocalRuntime {
    pub fn new(clock: Clock) -> Self {
        let queue = Arc::new(LocalQueue::new());
        let timer = Timer::new(clock);
        let handle = Handle {
            sched: queue.clone(),
            timer: timer.clone(),
            reactor: None,
        };
        LocalRuntime {
            handle,
            queue,
            timer,
        }
    }
    pub fn spawn<F>(&self, f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle.spawn(f)
    }
    pub fn advance(&self, d: Duration) {
        self.timer.advance(d);
    }
    fn pop(&self) -> Option<Arc<Task>> {
        self.queue.q.lock().pop_front()
    }
    /// Runs the tasks that are queued now, once each.
    pub(crate) fn run_until_stalled_once(&self) {
        let _g = enter(&self.handle);
        let queued = self.queue.q.lock().len();
        for t in (0..queued).map_while(|_| self.pop()) {
            t.run();
        }
    }
    /// Runs every ready task and every due timer until nothing more can make progress without time passing.
    pub fn run_until_stalled(&self) -> usize {
        let _g = enter(&self.handle);
        let mut total = 0;
        loop {
            let fired = self.timer.fire_due();
            // only what is queued now: a task that keeps yielding must not keep the timers waiting
            let mut ran = 0;
            let queued = self.queue.q.lock().len();
            for t in (0..queued).map_while(|_| self.pop()) {
                t.run();
                ran += 1;
            }
            total += ran;
            if fired == 0 && ran == 0 {
                return total;
            }
        }
    }
    pub fn block_on<F: Future>(&self, fut: F) -> F::Output {
        let _g = enter(&self.handle);
        let waker = Waker::from(Arc::new(LocalRootWake(self.queue.clone())));
        let mut cx = Context::from_waker(&waker);
        let mut fut = pin!(fut);
        self.queue.root.store(true, SeqCst);
        loop {
            if self.queue.root.swap(false, SeqCst)
                && let Poll::Ready(v) = fut.as_mut().poll(&mut cx)
            {
                return v;
            }
            self.timer.fire_due();
            let mut ran = false;
            let queued = self.queue.q.lock().len();
            for t in (0..queued).map_while(|_| self.pop()) {
                t.run();
                ran = true;
                if self.queue.root.load(SeqCst) {
                    break; // let the root future make progress promptly
                }
            }
            if ran || self.queue.root.load(SeqCst) {
                continue;
            }
            let mut g = self.queue.q.lock();
            if g.is_empty() && !self.queue.root.load(SeqCst) {
                let now = self.timer.now();
                match self.timer.next_deadline() {
                    Some(d) if d <= now => {} // already due: go round and fire it
                    Some(d) if matches!(self.timer.clock, Clock::Real(_)) => {
                        self.queue
                            .cv
                            .wait_for(&mut g, Duration::from_nanos(d - now));
                    }
                    // a manual clock only moves through `Timer::advance`, which wakes whoever is due
                    _ => self.queue.cv.wait(&mut g),
                }
            }
        }
    }
}
impl Drop for LocalRuntime {
    fn drop(&mut self) {
        let _g = enter(&self.handle); // destructors may spawn
        self.queue.owned.close();
        self.queue.owned.cancel_all();
        let queued = std::mem::take(&mut *self.queue.q.lock());
        drop(queued);
        self.timer.clear();
    }
}
