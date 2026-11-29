//! `yield_now`, and futures that run several futures on ONE task: `join2`, `join_all` and `select2`.
//!
//! `select2` drops the loser at once. That is only safe for futures that lose nothing when dropped mid-await.

use std::pin::Pin;
use std::task::{Context, Poll};

pub struct YieldNow(bool);
pub fn yield_now() -> YieldNow {
    YieldNow(false)
}
impl Future for YieldNow {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref(); // "poll me again, but after everybody else": RUNNING -> NOTIFIED -> back of the queue
        Poll::Pending
    }
}

enum MaybeDone<F: Future> {
    Pending(Pin<Box<F>>),
    Done(Option<F::Output>),
}
impl<F: Future> MaybeDone<F> {
    fn new(f: F) -> Self {
        MaybeDone::Pending(Box::pin(f))
    }
    fn poll_done(&mut self, cx: &mut Context<'_>) -> bool {
        if let MaybeDone::Pending(f) = self {
            match f.as_mut().poll(cx) {
                Poll::Ready(v) => *self = MaybeDone::Done(Some(v)),
                Poll::Pending => return false,
            }
        }
        true
    }
    fn take(&mut self) -> F::Output {
        match self {
            MaybeDone::Done(v) => v.take().expect("taken twice"),
            MaybeDone::Pending(_) => unreachable!(),
        }
    }
}
/// Runs both futures concurrently on the SAME task (no spawn); output when both are done. Dropping it cancels both.
pub struct Join2<A: Future, B: Future> {
    a: MaybeDone<A>,
    b: MaybeDone<B>,
}
impl<A: Future, B: Future> Unpin for Join2<A, B> {} // all fields are boxed/owned; nothing is pinned in place
pub fn join2<A: Future, B: Future>(a: A, b: B) -> Join2<A, B> {
    Join2 {
        a: MaybeDone::new(a),
        b: MaybeDone::new(b),
    }
}
impl<A: Future, B: Future> Future for Join2<A, B> {
    type Output = (A::Output, B::Output);
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let t = self.get_mut();
        let (da, db) = (t.a.poll_done(cx), t.b.poll_done(cx)); // poll both even if the first is done: no short circuit
        if da && db {
            Poll::Ready((t.a.take(), t.b.take()))
        } else {
            Poll::Pending
        }
    }
}
pub struct JoinAll<F: Future>(Vec<MaybeDone<F>>);
impl<F: Future> Unpin for JoinAll<F> {}
pub fn join_all<F: Future>(fs: impl IntoIterator<Item = F>) -> JoinAll<F> {
    JoinAll(fs.into_iter().map(MaybeDone::new).collect())
}
impl<F: Future> Future for JoinAll<F> {
    type Output = Vec<F::Output>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let t = self.get_mut();
        let mut all = true;
        for m in t.0.iter_mut() {
            all &= m.poll_done(cx);
        }
        if all {
            Poll::Ready(t.0.iter_mut().map(MaybeDone::take).collect())
        } else {
            Poll::Pending
        }
    }
}
#[derive(Debug, PartialEq)]
pub enum Either<L, R> {
    Left(L),
    Right(R),
}
/// First-to-finish wins; `a` is polled first (biased). The loser is DROPPED: only cancel-safe futures may lose.
pub struct Select2<A: Future, B: Future> {
    a: Option<Pin<Box<A>>>,
    b: Option<Pin<Box<B>>>,
}
pub fn select2<A: Future, B: Future>(a: A, b: B) -> Select2<A, B> {
    Select2 {
        a: Some(Box::pin(a)),
        b: Some(Box::pin(b)),
    }
}
impl<A: Future, B: Future> Future for Select2<A, B> {
    type Output = Either<A::Output, B::Output>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let t = self.get_mut();
        assert!(t.a.is_some(), "Select2 polled after it returned");
        if let Some(Poll::Ready(v)) = t.a.as_mut().map(|f| f.as_mut().poll(cx)) {
            t.a = None;
            t.b = None; // cancel the loser right now
            return Poll::Ready(Either::Left(v));
        }
        if let Some(Poll::Ready(v)) = t.b.as_mut().map(|f| f.as_mut().poll(cx)) {
            t.a = None;
            t.b = None;
            return Poll::Ready(Either::Right(v));
        }
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::pin::pin;
    use std::task::Waker;

    fn poll_once<F: Future>(f: Pin<&mut F>) -> Poll<F::Output> {
        f.poll(&mut Context::from_waker(Waker::noop()))
    }

    /// Ready at once or never, and notes when it is dropped.
    struct Noted<'a> {
        ready: bool,
        dropped: &'a Cell<bool>,
    }
    impl Future for Noted<'_> {
        type Output = &'static str;
        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<&'static str> {
            if self.ready {
                Poll::Ready("b")
            } else {
                Poll::Pending
            }
        }
    }
    impl Drop for Noted<'_> {
        fn drop(&mut self) {
            self.dropped.set(true);
        }
    }

    #[test]
    fn select2_prefers_the_first_and_drops_the_loser_before_it_returns() {
        let dropped = Cell::new(false);
        let mut s = pin!(select2(
            async { "a" },
            Noted {
                ready: true,
                dropped: &dropped
            }
        ));
        assert_eq!(
            poll_once(s.as_mut()),
            Poll::Ready(Either::Left("a")),
            "biased: `a` is polled first"
        );
        assert!(
            dropped.get(),
            "the loser must be dropped at once, not when the select is"
        );
    }

    #[test]
    fn join2_polls_both_even_when_the_first_is_pending() {
        let dropped = Cell::new(false);
        let polled = Cell::new(false);
        let mut j = pin!(join2(std::future::pending::<()>(), async {
            polled.set(true);
            Noted {
                ready: false,
                dropped: &dropped,
            }
            .ready
        }));
        assert!(poll_once(j.as_mut()).is_pending());
        assert!(
            polled.get(),
            "no short circuit: the second future runs on the same poll"
        );
    }

    #[test]
    fn yield_now_is_pending_once_and_wakes_itself() {
        let mut y = pin!(yield_now());
        assert!(poll_once(y.as_mut()).is_pending());
        assert!(poll_once(y.as_mut()).is_ready());
    }
}
