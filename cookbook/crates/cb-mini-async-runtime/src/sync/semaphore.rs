//! `Semaphore` and `Notify`: simpler than tokio's. Both wake every waiter, and `Notify` keeps a single flag.

use std::future::poll_fn;
use std::sync::Arc;
use std::task::{Poll, Waker};

use parking_lot::Mutex;

pub struct Semaphore {
    st: Mutex<(usize, Vec<Waker>)>,
}
pub struct Permit(Arc<Semaphore>);
impl Semaphore {
    pub fn new(n: usize) -> Arc<Semaphore> {
        Arc::new(Semaphore {
            st: Mutex::new((n, Vec::new())),
        })
    }
    pub async fn acquire(self: &Arc<Self>) -> Permit {
        poll_fn(|cx| {
            let mut g = self.st.lock();
            if g.0 > 0 {
                g.0 -= 1;
                return Poll::Ready(Permit(self.clone()));
            }
            if !g.1.iter().any(|w| w.will_wake(cx.waker())) {
                g.1.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let ws = {
            let mut g = self.0.st.lock();
            g.0 += 1;
            std::mem::take(&mut g.1)
        };
        ws.into_iter().for_each(Waker::wake);
    }
}
/// `notify_one` stores at most one permit, so notify-before-wait is not lost. Unlike tokio, which picks a waiter for each
/// call, this keeps one flag: two calls made before a waiter runs release one waiter only.
pub struct Notify {
    st: Mutex<(bool, Vec<Waker>)>,
}
impl Default for Notify {
    fn default() -> Self {
        Self::new()
    }
}
impl Notify {
    pub fn new() -> Notify {
        Notify {
            st: Mutex::new((false, Vec::new())),
        }
    }
    pub fn notify_one(&self) {
        let ws = {
            let mut g = self.st.lock();
            g.0 = true;
            std::mem::take(&mut g.1)
        };
        ws.into_iter().for_each(Waker::wake);
    }
    pub async fn notified(&self) {
        poll_fn(|cx| {
            let mut g = self.st.lock();
            if g.0 {
                g.0 = false;
                return Poll::Ready(());
            }
            if !g.1.iter().any(|w| w.will_wake(cx.waker())) {
                g.1.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::pin;
    use std::task::{Context, Poll};

    fn poll_once<F: Future>(f: F) -> Poll<F::Output> {
        pin!(f).poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn two_notifies_before_any_wait_release_one_waiter() {
        let n = Notify::new();
        n.notify_one();
        n.notify_one();
        assert!(poll_once(n.notified()).is_ready());
        assert!(
            poll_once(n.notified()).is_pending(),
            "one flag, not a count: the header's documented limit"
        );
    }

    #[test]
    fn a_permit_comes_back_when_it_is_dropped() {
        let sem = Semaphore::new(1);
        let Poll::Ready(permit) = poll_once(sem.acquire()) else {
            panic!("the first permit is free")
        };
        assert!(poll_once(sem.acquire()).is_pending());
        drop(permit);
        assert!(poll_once(sem.acquire()).is_ready());
    }
}
