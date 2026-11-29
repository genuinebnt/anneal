//! Sections 5 and 6: retries with backoff and jitter on the virtual clock, an ack lost after processing, and the
//! dead-letter list: a permanent failure, retries that run out, a re-drive, and a sender whose clock is off.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use super::world::{World, event, wait_for};
use crate::sender::Sender;
use crate::signature::TOLERANCE;

pub async fn retries(w: &mut World) {
    let World {
        rx,
        clock,
        tx,
        processed,
        ..
    } = w;
    println!("\n==== 5. sender retries: backoff + jitter, injected clock ====");
    rx.fail_left.store(2, SeqCst);
    rx.fail_status.store(503, SeqCst);
    let h0 = rx.hits.load(SeqCst);
    let t_before = clock.load(SeqCst);
    let attempts = tx.deliver("evt_200", &event("evt_200", 10)).await;
    assert_eq!(attempts, 3, "2 failures + 1 success");
    assert_eq!(rx.hits.load(SeqCst) - h0, 3);
    assert_eq!(tx.delays.len(), 2);
    assert!(
        (15..=30).contains(&tx.delays[0]) && (30..=60).contains(&tx.delays[1]),
        "delays {:?}",
        tx.delays
    );
    assert_eq!(
        clock.load(SeqCst) - t_before,
        tx.delays.iter().sum::<u64>(),
        "virtual time advanced by exactly the backoff"
    );
    // 408 is retryable too
    rx.fail_left.store(1, SeqCst);
    rx.fail_status.store(408, SeqCst);
    assert_eq!(tx.deliver("evt_201", &event("evt_201", 11)).await, 2);
    // ack lost AFTER processing: the retry is a duplicate and must not be processed twice
    rx.fail_after_processing.store(true, SeqCst);
    rx.fail_left.store(1, SeqCst);
    assert_eq!(tx.deliver("evt_202", &event("evt_202", 12)).await, 2);
    rx.fail_after_processing.store(false, SeqCst);
    wait_for(|| {
        processed
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.as_str() == "evt_202")
            .count()
            >= 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        processed
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.as_str() == "evt_202")
            .count(),
        1,
        "effectively-once"
    );
    println!("   evt_202 was delivered twice on the wire but processed once");
}

pub async fn dead_letters(w: &mut World) {
    let World {
        c,
        rx,
        clock,
        tx,
        processed,
        ..
    } = w;
    let url = w.url.clone();
    println!("\n==== 6. permanent failure vs exhausted retries -> dead-letter queue ====");
    let mut bad_tx = Sender::new(c, url.clone(), &["whsec_wrong"], clock.clone());
    let h0 = rx.hits.load(SeqCst);
    assert_eq!(
        bad_tx.deliver("evt_300", &event("evt_300", 1)).await,
        1,
        "400 is permanent: no retry"
    );
    assert_eq!(rx.hits.load(SeqCst) - h0, 1);
    assert_eq!(bad_tx.dlq.len(), 1);
    rx.fail_left.store(1000, SeqCst);
    rx.fail_status.store(500, SeqCst);
    let h0 = rx.hits.load(SeqCst);
    assert_eq!(
        tx.deliver("evt_301", &event("evt_301", 2)).await,
        5,
        "max_attempts = 5"
    );
    assert_eq!(rx.hits.load(SeqCst) - h0, 5);
    assert_eq!(tx.dlq.len(), 1);
    println!(
        "   DLQ: {} (attempts {}, reason {})",
        tx.dlq[0].event_id, tx.dlq[0].attempts, tx.dlq[0].reason
    );
    assert_eq!(tx.delays.len(), 2 + 1 + 1 + 4);
    assert!(tx.delays[tx.delays.len() - 1] <= 240 && tx.delays[tx.delays.len() - 1] >= 120);
    // outage over: re-drive the dead letters
    rx.fail_left.store(0, SeqCst);
    for d in std::mem::take(&mut tx.dlq) {
        println!("   re-driving {} ({})", d.event_id, d.reason);
        assert_eq!(tx.deliver(&d.event_id, &d.payload).await, 1);
    }
    assert!(tx.dlq.is_empty());
    wait_for(|| processed.lock().unwrap().iter().any(|i| i == "evt_301")).await;

    // a sender whose clock is off by more than the window gets 400, and 400 is not retried
    let skewed = Arc::new(AtomicU64::new(clock.load(SeqCst) + TOLERANCE + 1));
    let mut late = Sender::new(c, url.clone(), &["whsec_old_7f3a"], skewed);
    assert_eq!(late.deliver("evt_302", &event("evt_302", 2)).await, 1);
    assert_eq!(
        late.dlq[0].reason, "HTTP 400",
        "a genuine event, dead at once"
    );
}
