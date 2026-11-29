//! A bounded mpsc channel with waker-based backpressure. A full channel parks the sender's waker; a `recv` wakes
//! every waiting sender. `send` and `recv` are cancel safe.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::Arc;
use std::task::{Poll, Waker};

use parking_lot::Mutex;

struct ChanSt<T> {
    q: VecDeque<T>,
    rx_waker: Option<Waker>,
    tx_wakers: Vec<Waker>,
    senders: usize,
    rx_closed: bool,
    max_len: usize,
}
struct Chan<T> {
    st: Mutex<ChanSt<T>>,
    cap: usize,
}
pub struct MpscSender<T>(Arc<Chan<T>>);
pub struct MpscReceiver<T>(Arc<Chan<T>>);
pub fn mpsc_channel<T>(cap: usize) -> (MpscSender<T>, MpscReceiver<T>) {
    assert!(cap > 0);
    let c = Arc::new(Chan {
        st: Mutex::new(ChanSt {
            q: VecDeque::new(),
            rx_waker: None,
            tx_wakers: Vec::new(),
            senders: 1,
            rx_closed: false,
            max_len: 0,
        }),
        cap,
    });
    (MpscSender(c.clone()), MpscReceiver(c))
}
impl<T> Clone for MpscSender<T> {
    fn clone(&self) -> Self {
        self.0.st.lock().senders += 1;
        MpscSender(self.0.clone())
    }
}
impl<T> Drop for MpscSender<T> {
    fn drop(&mut self) {
        let w = {
            let mut g = self.0.st.lock();
            g.senders -= 1;
            if g.senders == 0 {
                g.rx_waker.take()
            } else {
                None
            }
        };
        if let Some(w) = w {
            w.wake();
        }
    }
}
impl<T> Drop for MpscReceiver<T> {
    fn drop(&mut self) {
        let (ws, queued, own) = {
            let mut g = self.0.st.lock();
            g.rx_closed = true;
            (
                std::mem::take(&mut g.tx_wakers),
                std::mem::take(&mut g.q),
                g.rx_waker.take(),
            )
        };
        // Senders keep the channel alive, so queued values must be dropped here: one may hold a reply channel whose
        // other end is waiting. Dropped outside the lock, because their destructors may use this channel.
        drop((queued, own));
        ws.into_iter().for_each(Waker::wake);
    }
}
impl<T> MpscSender<T> {
    /// Waits for a free slot (cancel safe: if dropped while waiting, nothing was enqueued). Err(v) if receiver is gone.
    pub async fn send(&self, v: T) -> Result<(), T> {
        let mut val = Some(v);
        poll_fn(|cx| {
            let mut g = self.0.st.lock();
            if g.rx_closed {
                return Poll::Ready(Err(val.take().unwrap()));
            }
            if g.q.len() < self.0.cap {
                g.q.push_back(val.take().unwrap());
                g.max_len = g.max_len.max(g.q.len());
                let w = g.rx_waker.take();
                drop(g);
                if let Some(w) = w {
                    w.wake();
                }
                return Poll::Ready(Ok(()));
            }
            if !g.tx_wakers.iter().any(|w| w.will_wake(cx.waker())) {
                g.tx_wakers.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}
impl<T> MpscReceiver<T> {
    pub fn max_observed_len(&self) -> usize {
        self.0.st.lock().max_len
    }
    /// Cancel safe: an item is only removed from the queue in the same poll that returns it.
    pub async fn recv(&mut self) -> Option<T> {
        poll_fn(|cx| {
            let mut g = self.0.st.lock();
            if let Some(v) = g.q.pop_front() {
                // wake ALL blocked senders: waking one could waste the wake on a sender that was since cancelled
                let ws = std::mem::take(&mut g.tx_wakers);
                drop(g);
                ws.into_iter().for_each(Waker::wake);
                return Poll::Ready(Some(v));
            }
            if g.senders == 0 {
                return Poll::Ready(None);
            }
            let old = g.rx_waker.replace(cx.waker().clone());
            drop(g);
            drop(old);
            Poll::Pending
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::pin;
    use std::task::Context;

    fn poll_once<F: Future>(f: F) -> Poll<F::Output> {
        pin!(f).poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn a_send_dropped_while_waiting_enqueues_nothing() {
        let (tx, mut rx) = mpsc_channel::<u8>(1);
        assert_eq!(poll_once(tx.send(1)), Poll::Ready(Ok(())));
        assert!(poll_once(tx.send(2)).is_pending(), "the channel is full");
        assert_eq!(poll_once(rx.recv()), Poll::Ready(Some(1)));
        assert!(
            poll_once(rx.recv()).is_pending(),
            "the cancelled send must not have left 2 behind"
        );
        drop(tx);
        assert_eq!(poll_once(rx.recv()), Poll::Ready(None), "no senders left");
        assert_eq!(rx.max_observed_len(), 1);
    }
}
