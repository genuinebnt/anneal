//! Tasks: a boxed future plus a small state machine in one atomic.
//!
//! IDLE -> SCHEDULED -> RUNNING -> (NOTIFIED) -> IDLE | COMPLETE. Only the thread that wins IDLE -> SCHEDULED queues the
//! task, so two workers never poll one future at once. A wake during RUNNING sets NOTIFIED, and the poller queues the
//! task again after `Pending`, so no wake-up is lost. `OwnedTasks` lists every live task of one executor, because a
//! waiting task is in no queue and shutdown still has to destroy it.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll, Wake, Waker};

use parking_lot::{Mutex, RwLock};

use crate::counters::{LIVE_TASKS, POLL_VIOLATIONS, TOTAL_POLLS};

const IDLE: u8 = 0;
const SCHEDULED: u8 = 1;
const RUNNING: u8 = 2;
const NOTIFIED: u8 = 3;
const COMPLETE: u8 = 4;

type BoxFut = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) trait Scheduler: Send + Sync {
    fn schedule(&self, task: Arc<Task>);
    fn owned(&self) -> &OwnedTasks;
}

/// Every task of one executor that may still hold a future. Shutdown needs it, because a waiting task is in no queue.
#[derive(Default)]
pub(crate) struct OwnedTasks {
    closed: RwLock<bool>,
    next_id: AtomicU64,
    pub(crate) live: Mutex<HashMap<u64, Weak<Task>>>,
}
impl OwnedTasks {
    /// Calls `push` unless the executor is closed, in which case the reference is just dropped. The read lock is held
    /// across the push, so nothing can be queued after `close` has returned.
    pub(crate) fn push_if_open(&self, task: Arc<Task>, push: impl FnOnce(Arc<Task>)) {
        let closed = self.closed.read();
        if *closed {
            drop(closed);
            drop(task); // outside the lock: this may run a destructor
        } else {
            push(task);
        }
    }
    pub(crate) fn close(&self) {
        *self.closed.write() = true;
    }
    /// Destroys every remaining future. Only call it after `close`, when no thread can run tasks any more.
    pub(crate) fn cancel_all(&self) {
        // collect first: no destructor may run while the list is locked
        let tasks: Vec<Arc<Task>> = std::mem::take(&mut *self.live.lock())
            .into_values()
            .filter_map(|t| t.upgrade())
            .collect();
        for task in &tasks {
            task.destroy();
        }
    }
}

pub(crate) struct Task {
    pub(crate) id: u64,
    state: AtomicU8,
    pub(crate) aborted: AtomicBool,
    polling: AtomicBool, // debug assertion: set while some thread is inside poll()
    future: Mutex<Option<BoxFut>>,
    sched: Arc<dyn Scheduler>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.sched.owned().live.lock().remove(&self.id);
        LIVE_TASKS.fetch_sub(1, SeqCst);
    }
}

impl Task {
    pub(crate) fn new(fut: BoxFut, sched: Arc<dyn Scheduler>) -> Arc<Task> {
        LIVE_TASKS.fetch_add(1, SeqCst);
        // born SCHEDULED: the spawner enqueues it exactly once
        Arc::new(Task {
            id: sched.owned().next_id.fetch_add(1, Relaxed),
            state: AtomicU8::new(SCHEDULED),
            aborted: AtomicBool::new(false),
            polling: AtomicBool::new(false),
            future: Mutex::new(Some(fut)),
            sched,
        })
    }

    /// The only way a task is ever enqueued after birth. IDLE -> SCHEDULED enqueues (CAS winner only); RUNNING ->
    /// NOTIFIED records the wake so the running poller re-schedules; SCHEDULED/NOTIFIED stay as they are but are still
    /// WRITTEN: the release makes what the waker did before visible to the run that follows. COMPLETE is final.
    pub(crate) fn notify(self: &Arc<Self>) {
        let mut cur = self.state.load(Acquire);
        while cur != COMPLETE {
            let next = match cur {
                IDLE => SCHEDULED,
                RUNNING => NOTIFIED,
                unchanged => unchanged,
            };
            match self.state.compare_exchange_weak(cur, next, AcqRel, Acquire) {
                Ok(_) => {
                    if cur == IDLE {
                        self.sched.schedule(self.clone());
                    }
                    return;
                }
                Err(actual) => cur = actual,
            }
        }
    }

    /// Drops the future instead of polling it. The caller must be the only one who could poll: the run that dequeued
    /// the task, or shutdown after the threads have stopped.
    fn destroy(&self) {
        let fut = self.future.lock().take();
        drop(fut); // the harness contains panics and reports to the JoinHandle once the user's future is gone
        self.state.swap(COMPLETE, AcqRel);
    }

    /// Called by whichever worker dequeued the task (it owns the SCHEDULED token). The swap reads the latest wake and
    /// acquires what that waker published. A plain store would acquire nothing.
    pub(crate) fn run(self: Arc<Self>) {
        self.state.swap(RUNNING, AcqRel);
        if self.aborted.load(Acquire) {
            self.destroy();
            return;
        }
        let waker = Waker::from(self.clone());
        let mut cx = Context::from_waker(&waker);
        let mut slot = self.future.lock();
        if self.polling.swap(true, SeqCst) {
            POLL_VIOLATIONS.fetch_add(1, SeqCst); // would mean two threads polled this task at once
        }
        TOTAL_POLLS.fetch_add(1, Relaxed);
        let res = match slot.as_mut() {
            Some(f) => f.as_mut().poll(&mut cx),
            None => Poll::Ready(()),
        };
        self.polling.store(false, SeqCst);
        match res {
            Poll::Ready(()) => {
                let dead = slot.take();
                drop(slot);
                drop(dead);
                self.state.swap(COMPLETE, AcqRel);
            }
            Poll::Pending => {
                drop(slot);
                if self
                    .state
                    .compare_exchange(RUNNING, IDLE, AcqRel, Acquire)
                    .is_err()
                {
                    // a wake arrived during the poll (state == NOTIFIED): poll again, exactly once
                    // a swap, not a store: it keeps the release of a wake that arrived since the failed exchange
                    self.state.swap(SCHEDULED, AcqRel);
                    self.sched.schedule(self.clone());
                }
            }
        }
    }
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        self.notify();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combinators::yield_now;
    use crate::join::spawn_on;
    use crate::local::LocalQueue;

    fn queue() -> (Arc<LocalQueue>, Arc<dyn Scheduler>) {
        let q = Arc::new(LocalQueue::new());
        let sched: Arc<dyn Scheduler> = q.clone();
        (q, sched)
    }

    fn pop(q: &LocalQueue) -> Arc<Task> {
        q.q.lock().pop_front().expect("a queued task")
    }

    #[test]
    fn two_wakes_of_an_idle_task_queue_it_once() {
        let (q, sched) = queue();
        let handle = spawn_on(&sched, std::future::pending::<()>());
        let task = pop(&q);
        let waker = Waker::from(task.clone());
        task.clone().run();
        assert_eq!((q.q.lock().len(), task.state.load(SeqCst)), (0, IDLE));
        waker.wake_by_ref();
        waker.wake_by_ref();
        assert_eq!(
            (q.q.lock().len(), task.state.load(SeqCst)),
            (1, SCHEDULED),
            "only the winner of IDLE -> SCHEDULED queues the task"
        );
        drop(std::mem::take(&mut *q.q.lock()));
        drop((waker, task, handle));
    }

    #[test]
    fn a_wake_during_the_poll_queues_the_task_again_and_complete_is_final() {
        let (q, sched) = queue();
        let handle = spawn_on(&sched, yield_now());
        let task = pop(&q);
        let waker = Waker::from(task.clone());
        task.run(); // yield_now wakes itself while RUNNING, then returns Pending
        assert_eq!(
            q.q.lock().len(),
            1,
            "the wake from inside the poll was lost"
        );
        pop(&q).run();
        assert!(handle.is_finished());
        waker.wake_by_ref();
        assert_eq!(q.q.lock().len(), 0, "a finished task was queued again");
    }
}
