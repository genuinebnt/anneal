//! Sections 7 and 8: rotating the secret with two active at once, and a presigned request that cannot be re-sent after
//! the window. Then the last check: every event was processed exactly once.

use std::sync::atomic::Ordering::SeqCst;

use super::world::{World, event, wait_for};
use crate::sender::Sender;
use crate::signature::{TOLERANCE, sign_header};
use crate::transcript::call;

pub async fn secret_rotation(w: &World) {
    let World { c, rx, clock, .. } = w;
    let url = w.url.clone();
    println!("\n==== 7. secret rotation with two active secrets ====");
    // step 1: receiver learns the new secret (accepts both); senders still use old
    rx.secrets.write().unwrap().push("whsec_new_91bc".into());
    let mut old_tx = Sender::new(c, url.clone(), &["whsec_old_7f3a"], clock.clone());
    assert_eq!(old_tx.deliver("evt_400", &event("evt_400", 3)).await, 1);
    // step 2: sender switches to the new secret
    let mut new_tx = Sender::new(c, url.clone(), &["whsec_new_91bc"], clock.clone());
    assert_eq!(new_tx.deliver("evt_401", &event("evt_401", 4)).await, 1);
    // alternative: sender signs with both (two v1= entries): works against a receiver that knows either
    let both = sign_header(
        &["whsec_old_7f3a", "whsec_new_91bc"],
        clock.load(SeqCst),
        b"x",
    );
    assert_eq!(both.matches("v1=").count(), 2);
    println!("   dual-signed header: {}...", &both[..40]);
    // step 3: the old secret is retired
    rx.secrets
        .write()
        .unwrap()
        .retain(|s| s != "whsec_old_7f3a");
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(
                    &["whsec_old_7f3a"],
                    clock.load(SeqCst),
                    b"{\"id\":\"evt_402\"}",
                ),
            )
            .body("{\"id\":\"evt_402\"}"),
        "after retiring the old secret, the old key is rejected",
    )
    .await;
    assert_eq!(r.status, 400);
    assert_eq!(new_tx.deliver("evt_403", &event("evt_403", 5)).await, 1);
}

pub async fn presigned_after_the_window(w: &World) {
    let World { c, clock, .. } = w;
    let url = w.url.clone();
    println!("\n==== 8. a presigned request cannot be retried after the window ====");
    let stale_body = event("evt_500", 9);
    let stale_sig = sign_header(
        &["whsec_new_91bc"],
        clock.load(SeqCst),
        stale_body.as_bytes(),
    );
    clock.fetch_add(TOLERANCE + 1, SeqCst);
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", &stale_sig)
            .body(stale_body.clone()),
        "sender re-sent the OLD signed request 301s later",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["status"].as_str()),
        (400, Some("timestamp outside tolerance"))
    );
    println!("   => that is why the sender re-signs with a fresh timestamp on every attempt.");
}

/// No event was processed twice, then the server stops.
pub async fn finish(w: World) {
    let processed = &w.processed;
    wait_for(|| processed.lock().unwrap().len() >= 9).await;
    let mut p = processed.lock().unwrap().clone();
    p.sort();
    p.dedup();
    assert_eq!(
        p.len(),
        processed.lock().unwrap().len(),
        "no event processed twice"
    );
    println!(
        "\nprocessed exactly once each: {:?}",
        processed.lock().unwrap()
    );
    w.srv.stop().await;
}
