//! The receiver without a network: a hand-off that fails must not be answered 2xx, and two copies of one event at
//! once must be handed on once.

use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::Duration;

use axum::body::Bytes;
use axum::http::HeaderMap;
use tokio::sync::mpsc;

use crate::receiver::{Rx, accept, accept_with};
use crate::signature::sign_header;

use super::world::T0;
/// A receiver that cannot hand an event on must not say 2xx, and must accept the retry later.
pub fn check_hand_off_failure() {
    let (closed, gone) = mpsc::unbounded_channel::<String>();
    drop(gone);
    let mut rx = Rx::new("whsec_test", Arc::new(AtomicU64::new(T0)), closed);
    let body = Bytes::from_static(br#"{"id":"evt_1"}"#);
    let mut headers = HeaderMap::new();
    let signature = sign_header(&["whsec_test"], T0, &body);
    headers.insert("webhook-signature", signature.parse().unwrap());
    assert_eq!(accept(&rx, &headers, &body).0, 503);
    let (open, mut queued) = mpsc::unbounded_channel::<String>();
    rx.queue = open;
    assert_eq!(accept(&rx, &headers, &body), (200, "accepted"));
    assert_eq!(queued.try_recv().ok().as_deref(), Some("evt_1"));
    assert_eq!(accept(&rx, &headers, &body), (200, "duplicate ignored"));
    assert!(queued.try_recv().is_err());

    // a validly signed request that reuses the id for another body is not a duplicate
    let changed = Bytes::from_static(br#"{"id":"evt_1","amount":9}"#);
    let mut other = HeaderMap::new();
    let signature = sign_header(&["whsec_test"], T0, &changed);
    other.insert("webhook-signature", signature.parse().unwrap());
    assert_eq!(accept(&rx, &other, &changed).0, 409);
    assert!(queued.try_recv().is_err());

    // only the first signature header counts
    let mut two = HeaderMap::new();
    two.append("webhook-signature", "t=0,v1=00".parse().unwrap());
    two.append("webhook-signature", headers["webhook-signature"].clone());
    assert_eq!(accept(&rx, &two, &body).0, 400);
}

/// The rule: no copy gets a 2xx for an id until a hand-off of that id has succeeded. `accept_with` keeps it
/// by holding one lock from "seen?" through the hand-off to the mark.
///
/// This check catches ONE way to break it: ask, hand off WITHOUT the lock, then mark. The first hand-off pauses
/// until a second copy reaches its own, or until 300 ms pass, so correct code does not fail here. (On a very
/// busy machine the second thread could start too late, and that split would pass.)
///
/// NOT caught, and both wrong:
///  * ask, unlock, then lock again to hand off and mark: both copies can pass "seen?" and both are handed on;
///  * mark first, unlock, hand off, unmark on failure: the second copy gets 200 while the first can still
///    fail, so the sender may stop retrying an event that was never handed on.
pub fn check_two_copies_at_once() {
    use std::sync::mpsc::channel;
    let (queue, _unused) = mpsc::unbounded_channel::<String>();
    let rx = Rx::new("whsec_test", Arc::new(AtomicU64::new(T0)), queue);
    let body = Bytes::from_static(br#"{"id":"evt_1"}"#);
    let mut headers = HeaderMap::new();
    let signature = sign_header(&["whsec_test"], T0, &body);
    headers.insert("webhook-signature", signature.parse().unwrap());
    let (first_inside, wait_for_first) = channel();
    let (second_inside, wait_for_second) = channel();
    let (rx, headers, body) = (&rx, &headers, &body);
    let handed_on = &AtomicU32::new(0);
    std::thread::scope(|s| {
        let first = s.spawn(move || {
            accept_with(rx, headers, body, |_| {
                first_inside.send(()).unwrap();
                let _ = wait_for_second.recv_timeout(Duration::from_millis(300));
                handed_on.fetch_add(1, SeqCst);
                true
            })
        });
        wait_for_first.recv().unwrap();
        let second = s.spawn(move || {
            accept_with(rx, headers, body, |_| {
                let _ = second_inside.send(());
                handed_on.fetch_add(1, SeqCst);
                true
            })
        });
        assert_eq!(first.join().unwrap(), (200, "accepted"));
        assert_eq!(second.join().unwrap(), (200, "duplicate ignored"));
    });
    assert_eq!(handed_on.load(SeqCst), 1, "handed on once");
}
