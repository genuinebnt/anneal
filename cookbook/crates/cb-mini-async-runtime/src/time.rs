//! Futures over the timer: `sleep`, `sleep_until`, `timeout` and `interval`. A `Sleep` stores its waker before it
//! checks `fired` again (register, then recheck), and dropping it removes its entry from the timer.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::task::{Context, Poll};
use std::time::Duration;

use parking_lot::Mutex;

use crate::context::current;
use crate::timer::{Timer, TimerKey, TimerState};

pub struct Sleep {
    timer: Arc<Timer>,
    deadline: u64,
    st: Arc<TimerState>,
    /// Where the timer keeps this sleep, once it has been polled.
    key: Option<TimerKey>,
}
impl Sleep {
    fn new(timer: Arc<Timer>, deadline: u64) -> Sleep {
        let st = Arc::new(TimerState {
            fired: AtomicBool::new(false),
            waker: Mutex::new(None),
        });
        Sleep {
            timer,
            deadline,
            st,
            key: None,
        }
    }
}
impl Future for Sleep {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.st.fired.load(SeqCst) || self.timer.now() >= self.deadline {
            return Poll::Ready(());
        }
        {
            // register-then-recheck: store the waker first, then look at `fired` again
            let mut w = self.st.waker.lock();
            let old = if w.as_ref().is_some_and(|old| old.will_wake(cx.waker())) {
                None
            } else {
                w.replace(cx.waker().clone())
            };
            drop(w);
            drop(old);
        }
        if self.key.is_none() {
            let key = self.timer.insert(self.deadline, self.st.clone());
            self.key = Some(key);
        }
        if self.st.fired.load(SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.timer.cancel(key); // a no-op if it has fired
        }
    }
}
fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}
pub fn now_ns() -> u64 {
    current().timer.now()
}
pub fn sleep_until(deadline_ns: u64) -> Sleep {
    Sleep::new(current().timer, deadline_ns)
}
pub fn sleep(d: Duration) -> Sleep {
    let t = current().timer;
    let deadline = t.now().saturating_add(nanos(d)); // sleep(Duration::MAX) means "for ever"
    Sleep::new(t, deadline)
}

#[derive(Debug, PartialEq)]
pub struct Elapsed;
/// Polls the future first, then the deadline: a value that is ready exactly at the deadline still wins. On expiry
/// the inner future is dropped immediately (cancellation), running its destructors.
pub struct Timeout<F: Future> {
    fut: Option<Pin<Box<F>>>,
    sleep: Sleep,
}
pub fn timeout<F: Future>(d: Duration, f: F) -> Timeout<F> {
    Timeout {
        fut: Some(Box::pin(f)),
        sleep: sleep(d),
    }
}
impl<F: Future> Future for Timeout<F> {
    type Output = Result<F::Output, Elapsed>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Some(f) = this.fut.as_mut()
            && let Poll::Ready(v) = f.as_mut().poll(cx)
        {
            this.fut = None;
            return Poll::Ready(Ok(v));
        }
        if Pin::new(&mut this.sleep).poll(cx).is_ready() {
            this.fut = None;
            return Poll::Ready(Err(Elapsed));
        }
        Poll::Pending
    }
}

pub struct Interval {
    timer: Arc<Timer>,
    period: u64,
    next: u64,
}
pub fn interval(period: Duration) -> Interval {
    let timer = current().timer;
    let next = timer.now();
    Interval {
        timer,
        period: nanos(period),
        next,
    }
}
impl Interval {
    /// First tick is immediate; missed ticks are delivered back-to-back (a "burst" policy, like tokio's default).
    pub async fn tick(&mut self) -> u64 {
        Sleep::new(self.timer.clone(), self.next).await;
        let t = self.next;
        self.next = self.next.saturating_add(self.period);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::LocalRuntime;
    use crate::timer::Clock;

    #[test]
    fn a_value_ready_at_the_deadline_still_wins() {
        let rt = LocalRuntime::new(Clock::manual());
        // `timeout` finds the timer through the current runtime, so it is made inside `block_on`
        let got = rt.block_on(async { timeout(Duration::ZERO, async { 5 }).await });
        assert_eq!(got, Ok(5));
    }

    #[test]
    fn sleep_until_and_now_ns_follow_the_manual_clock() {
        let rt = LocalRuntime::new(Clock::manual());
        let done = rt.spawn(async {
            let start = now_ns();
            sleep_until(start + 1_000).await;
            now_ns() - start
        });
        rt.run_until_stalled();
        assert!(!done.is_finished(), "fired before the clock moved");
        rt.advance(Duration::from_nanos(1_000));
        rt.run_until_stalled();
        assert_eq!(rt.block_on(done), Ok(1_000));
    }
}
