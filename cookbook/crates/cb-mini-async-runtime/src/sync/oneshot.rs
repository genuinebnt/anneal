//! A oneshot channel whose receiver is a future: one value, one waker slot, and every wake after the lock is released.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use parking_lot::Mutex;

struct OsInner<T> {
    value: Option<T>,
    rx_waker: Option<Waker>,
    tx_gone: bool,
    rx_gone: bool,
}
pub struct OsSender<T>(Arc<Mutex<OsInner<T>>>);
pub struct OsReceiver<T>(Arc<Mutex<OsInner<T>>>);
#[derive(Debug, PartialEq)]
pub struct RecvError;
pub fn oneshot<T>() -> (OsSender<T>, OsReceiver<T>) {
    let i = Arc::new(Mutex::new(OsInner {
        value: None,
        rx_waker: None,
        tx_gone: false,
        rx_gone: false,
    }));
    (OsSender(i.clone()), OsReceiver(i))
}
impl<T> OsSender<T> {
    pub fn send(self, v: T) -> Result<(), T> {
        let mut g = self.0.lock();
        if g.rx_gone {
            return Err(v);
        }
        g.value = Some(v);
        Ok(()) // Drop below sets tx_gone and wakes the receiver
    }
}
impl<T> Drop for OsSender<T> {
    fn drop(&mut self) {
        let w = {
            let mut g = self.0.lock();
            g.tx_gone = true;
            g.rx_waker.take()
        };
        if let Some(w) = w {
            w.wake();
        }
    }
}
impl<T> Drop for OsReceiver<T> {
    fn drop(&mut self) {
        let unread = {
            let mut g = self.0.lock();
            g.rx_gone = true;
            (g.value.take(), g.rx_waker.take())
        };
        drop(unread); // a value nobody will read is dropped now, outside the lock
    }
}
impl<T> Future for OsReceiver<T> {
    type Output = Result<T, RecvError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut g = self.0.lock();
        if let Some(v) = g.value.take() {
            return Poll::Ready(Ok(v));
        }
        if g.tx_gone {
            return Poll::Ready(Err(RecvError));
        }
        let old = g.rx_waker.replace(cx.waker().clone());
        drop(g);
        drop(old);
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::pin;
    use std::task::Waker;

    #[test]
    fn a_send_to_a_dropped_receiver_hands_the_value_back() {
        let (tx, rx) = oneshot::<u8>();
        drop(rx);
        assert_eq!(tx.send(5), Err(5));
    }

    #[test]
    fn a_dropped_sender_ends_the_wait_with_an_error() {
        let (tx, rx) = oneshot::<u8>();
        drop(tx);
        let got = pin!(rx).poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(got, Poll::Ready(Err(RecvError)));
    }
}
