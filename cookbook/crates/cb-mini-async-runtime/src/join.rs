//! How a task ends: the `Harness` around the user's future, and the `JoinHandle` that hears of the result.
//!
//! The future is destroyed first, and only then is the joiner told. A panic from a poll, from the future's destructor
//! or from dropping an output nobody wants is caught and does not reach the worker.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Weak};
use std::task::{Context, Poll, Waker};

use parking_lot::Mutex;

use crate::task::{Scheduler, Task};

#[derive(Debug, Clone, PartialEq)]
pub enum JoinError {
    Panic(String),
    Cancelled,
}

struct Slot<T> {
    result: Option<Result<T, JoinError>>,
    finished: bool,
    waker: Option<Waker>,
}
struct JoinInner<T> {
    slot: Mutex<Slot<T>>,
}
impl<T> JoinInner<T> {
    fn complete(&self, r: Result<T, JoinError>) {
        let waker = {
            let mut s = self.slot.lock();
            s.finished = true;
            s.result = Some(r);
            s.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

/// Drops a value whose destructor may panic, and keeps that panic away from the worker.
fn drop_quietly<T>(value: T) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(move || drop(value))) {
        std::mem::forget(payload); // its destructor could panic again
    }
}

/// Wraps the user future: catches panics from each poll and from its destructor, and tells the JoinHandle how it ended
/// only after the future is destroyed.
struct Harness<F: Future> {
    fut: Option<Pin<Box<F>>>,
    join: Option<Arc<JoinInner<F::Output>>>,
}
impl<F: Future> Harness<F> {
    fn finish(&mut self, ending: Result<F::Output, JoinError>) {
        let fut = self.fut.take();
        let destroyed = catch_unwind(AssertUnwindSafe(move || drop(fut))).map_err(panic_msg);
        let result = match (ending, destroyed) {
            (ending, Ok(())) => ending,
            (Err(JoinError::Panic(first)), Err(_)) => Err(JoinError::Panic(first)),
            (ending, Err(from_drop)) => {
                drop_quietly(ending);
                Err(JoinError::Panic(from_drop))
            }
        };
        if let Some(join) = self.join.take() {
            join.complete(result);
            drop_quietly(join); // if the handle is gone, this drops the output nobody took
        }
    }
}
impl<F: Future> Future for Harness<F> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        let fut = this.fut.as_mut().expect("polled after it finished");
        let ending = match catch_unwind(AssertUnwindSafe(|| fut.as_mut().poll(cx))) {
            Ok(Poll::Pending) => return Poll::Pending,
            Ok(Poll::Ready(v)) => Ok(v),
            Err(p) => Err(JoinError::Panic(panic_msg(p))),
        };
        this.finish(ending);
        Poll::Ready(())
    }
}
impl<F: Future> Drop for Harness<F> {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.finish(Err(JoinError::Cancelled));
        }
    }
}
fn panic_msg(p: Box<dyn Any + Send>) -> String {
    let msg = if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic>".into()
    };
    drop_quietly(p);
    msg
}

pub struct JoinHandle<T> {
    inner: Arc<JoinInner<T>>,
    /// Weak, so that a task nobody can wake any more is freed, and its handle learns of it.
    pub(crate) task: Weak<Task>,
}
impl<T> JoinHandle<T> {
    /// Marks the task; its next run drops the future instead of polling. Awaiting afterwards yields Cancelled.
    pub fn abort(&self) {
        if let Some(task) = self.task.upgrade() {
            task.aborted.store(true, Release);
            task.notify();
        }
    }
    pub fn is_finished(&self) -> bool {
        self.inner.slot.lock().finished
    }
}
impl<T> Future for JoinHandle<T> {
    type Output = Result<T, JoinError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut s = self.inner.slot.lock();
        if s.finished {
            let r = s.result.take();
            drop(s);
            return Poll::Ready(r.expect("JoinHandle polled after it returned the result"));
        }
        let old = s.waker.replace(cx.waker().clone());
        drop(s);
        drop(old); // dropping a waker can drop a whole task, so never under a lock
        Poll::Pending
    }
}

pub(crate) fn spawn_on<F>(sched: &Arc<dyn Scheduler>, fut: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let inner = Arc::new(JoinInner {
        slot: Mutex::new(Slot {
            result: None,
            finished: false,
            waker: None,
        }),
    });
    let h = Harness {
        fut: Some(Box::pin(fut)),
        join: Some(inner.clone()),
    };
    let task = Task::new(Box::pin(h), sched.clone());
    let handle = JoinHandle {
        inner,
        task: Arc::downgrade(&task),
    };
    // On a closed executor `schedule` drops the only strong reference: never polled, and the handle says Cancelled.
    sched
        .owned()
        .live
        .lock()
        .insert(task.id, handle.task.clone());
    sched.schedule(task);
    handle
}
