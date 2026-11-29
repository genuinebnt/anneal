//! The runtime context: a thread-local `Handle`, like tokio's `Handle::current`, so `spawn` and `sleep` work without
//! a handle in hand. `park_block_on` is `block_on` for a thread that is not a worker.

use std::cell::RefCell;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

use crate::join::{JoinHandle, spawn_on};
use crate::reactor::Reactor;
use crate::task::Scheduler;
use crate::timer::Timer;

#[derive(Clone)]
pub(crate) struct Handle {
    pub(crate) sched: Arc<dyn Scheduler>,
    pub(crate) timer: Arc<Timer>,
    pub(crate) reactor: Option<Arc<Reactor>>,
}
impl Handle {
    pub(crate) fn spawn<F>(&self, f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        spawn_on(&self.sched, f)
    }
}
thread_local! { static CURRENT: RefCell<Option<Handle>> = const { RefCell::new(None) }; }
pub(crate) struct EnterGuard(Option<Handle>);
impl Drop for EnterGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        CURRENT.with(|c| *c.borrow_mut() = prev);
    }
}
pub(crate) fn enter(h: &Handle) -> EnterGuard {
    EnterGuard(CURRENT.with(|c| c.borrow_mut().replace(h.clone())))
}
pub(crate) fn current() -> Handle {
    CURRENT
        .with(|c| c.borrow().clone())
        .expect("called outside of a runtime")
}
pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    current().spawn(f)
}

struct ParkWake {
    thread: thread::Thread,
    flag: AtomicBool,
}
impl Wake for ParkWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        // a swap: with two wakers, a second plain store would hide what the first one published
        self.flag.swap(true, AcqRel);
        self.thread.unpark();
    }
}
/// block_on for a thread that is not a worker: park until the root future's waker fires.
pub(crate) fn park_block_on<F: Future>(handle: &Handle, fut: F) -> F::Output {
    let _g = enter(handle);
    let pw = Arc::new(ParkWake {
        thread: thread::current(),
        flag: AtomicBool::new(false),
    });
    let waker = Waker::from(pw.clone());
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        while !pw.flag.swap(false, Acquire) {
            thread::park();
        }
    }
}
