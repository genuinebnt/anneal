//! Checks of the channels, the semaphore, `Notify` and the combinators.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::task::Poll;
use std::time::Duration;

use crate::checks::{Report, counting_waker, on_wake, poll_with, within};
use crate::combinators::{join_all, join2, yield_now};
use crate::local::LocalRuntime;
use crate::multi_thread::Runtime;
use crate::sync::mpsc::mpsc_channel;
use crate::sync::oneshot::{OsSender, RecvError, oneshot};
use crate::sync::semaphore::{Notify, Semaphore};
use crate::time::sleep;
use crate::timer::Clock;

pub fn t_sync(rep: &mut Report) {
    let rt = Runtime::new(4);
    // oneshot
    let (tx, rx) = oneshot();
    rt.spawn(async move {
        sleep(Duration::from_millis(2)).await;
        tx.send(42).unwrap();
    });
    assert_eq!(rt.block_on(rx), Ok(42));
    let (tx, rx) = oneshot::<u8>();
    drop(tx);
    assert_eq!(rt.block_on(rx), Err(RecvError));
    // bounded mpsc: capacity 4, 4 producers x 250, slow consumer
    let (tx, mut rx) = mpsc_channel::<(u32, u32)>(4);
    let producers: Vec<_> = (0..4u32)
        .map(|p| {
            let tx = tx.clone();
            rt.spawn(async move {
                for i in 0..250 {
                    tx.send((p, i)).await.unwrap();
                }
            })
        })
        .collect();
    drop(tx);
    let (n, per_producer_in_order, maxlen) = rt.block_on(async move {
        let mut last = [None::<u32>; 4];
        let (mut n, mut ordered) = (0, true);
        while let Some((p, i)) = rx.recv().await {
            if last[p as usize].is_some_and(|l| l + 1 != i) {
                ordered = false;
            }
            last[p as usize] = Some(i);
            n += 1;
            if n % 8 == 0 {
                yield_now().await; // slow consumer: producers must block
            }
        }
        (n, ordered, rx.max_observed_len())
    });
    rt.block_on(async {
        for p in producers {
            p.await.unwrap();
        }
    });
    assert_eq!(n, 1000);
    assert!(per_producer_in_order);
    assert!(maxlen <= 4, "queue exceeded its bound: {maxlen}");
    // send to a closed receiver returns the value
    let (tx, rx) = mpsc_channel::<u8>(1);
    drop(rx);
    assert_eq!(rt.block_on(tx.send(9)), Err(9));
    // semaphore bounds concurrency; notify stores a permit
    let sem = Semaphore::new(3);
    let (cur, max) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let hs: Vec<_> = (0..50)
        .map(|_| {
            let (sem, cur, max) = (sem.clone(), cur.clone(), max.clone());
            rt.spawn(async move {
                let _p = sem.acquire().await;
                let c = cur.fetch_add(1, SeqCst) + 1;
                max.fetch_max(c, SeqCst);
                sleep(Duration::from_millis(1)).await;
                cur.fetch_sub(1, SeqCst);
            })
        })
        .collect();
    rt.block_on(async {
        for h in hs {
            h.await.unwrap();
        }
    });
    assert!(max.load(SeqCst) <= 3 && max.load(SeqCst) >= 1);
    let nt = Arc::new(Notify::new());
    nt.notify_one(); // before anyone waits
    let n2 = nt.clone();
    rt.block_on(async move { n2.notified().await });
    let n3 = nt.clone();
    let waiter = rt.spawn(async move {
        n3.notified().await;
        5
    });
    rt.block_on(async {
        sleep(Duration::from_millis(5)).await;
        assert!(!waiter.is_finished());
        nt.notify_one();
        assert_eq!(waiter.await, Ok(5));
    });
    // join2 / join_all / select2 results
    let (a, b) = rt.block_on(join2(
        async {
            sleep(Duration::from_millis(3)).await;
            1
        },
        async {
            yield_now().await;
            "x"
        },
    ));
    assert_eq!((a, b), (1, "x"));
    let v = rt.block_on(join_all((0..10u64).map(|i| async move {
        yield_now().await;
        i * 2
    })));
    assert_eq!(v, (0..10).map(|i| i * 2).collect::<Vec<_>>());
    rep.add(
        "sync primitives",
        format!(
            "mpsc cap 4 -> max queue {maxlen}, 1000 msgs in order; sem max concurrency {}",
            max.load(SeqCst)
        ),
    );
}

pub fn t_dropped_receiver_drops_the_queue(rep: &mut Report) {
    let rt = LocalRuntime::new(Clock::manual());
    let (tx, rx) = mpsc_channel::<OsSender<u8>>(1);
    let (reply_tx, mut reply) = oneshot::<u8>();
    assert!(rt.block_on(tx.send(reply_tx)).is_ok());
    drop(rx);
    let (_, w) = counting_waker();
    assert_eq!(
        poll_with(&mut reply, &w),
        Poll::Ready(Err(RecvError)),
        "the request is still queued"
    );
    rep.add(
        "dropped receiver",
        "queued requests are destroyed, so their reply channels close".into(),
    );
}

/// A replaced waker may own the last reference to something that locks the same channel when dropped.
pub fn t_wakers_dropped_outside_locks(rep: &mut Report) {
    within("a replaced waker is dropped", || {
        let (tx, mut rx) = mpsc_channel::<u8>(1);
        let rt = LocalRuntime::new(Clock::manual());
        let mut recv = Box::pin(rx.recv());
        {
            let owned = tx.clone();
            let waker = on_wake(move || {
                let _ = &owned;
            });
            assert!(poll_with(&mut recv, &waker).is_pending());
        }
        // replacing it drops a sender of this channel
        let (_, w) = counting_waker();
        assert!(poll_with(&mut recv, &w).is_pending());
        drop(rt);
    });
    rep.add(
        "wakers and locks",
        "replacing a channel's waker cannot deadlock".into(),
    );
}
