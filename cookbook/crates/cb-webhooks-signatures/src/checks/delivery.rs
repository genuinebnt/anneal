//! Sections 1 to 4 over the wire: a signed delivery the receiver answers before its worker runs, a duplicate that is
//! answered but not processed, seven attacks that are refused, and why the MAC must cover the raw bytes.

use std::time::Duration;

use super::world::{T0, World, event, wait_for};
use crate::signature::sign_header;
use crate::transcript::call;

pub async fn signed_delivery(w: &World) {
    let World {
        c, processed, gate, ..
    } = w;
    let url = w.url.clone();
    println!("==== 1. a signed delivery, as the wire sees it ====");
    let body = event("evt_001", 1200);
    let sig = sign_header(&["whsec_old_7f3a"], T0, body.as_bytes());
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", &sig)
            .header("content-type", "application/json")
            .body(body.clone()),
        "sender -> receiver (receiver ACKs before processing)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["status"].as_str()),
        (200, Some("accepted"))
    );
    assert!(sig.starts_with("t=1700000000,v1=") && sig.len() == "t=1700000000,v1=".len() + 64);
    assert_eq!(
        processed.lock().unwrap().len(),
        0,
        "worker is still blocked: the ack did not wait for processing"
    );
    gate.add_permits(1000);
    wait_for(|| processed.lock().unwrap().len() == 1).await;
    println!(
        "   processed asynchronously after the ack: {:?}",
        processed.lock().unwrap()
    );
}

pub async fn duplicates(w: &World) {
    let World { c, processed, .. } = w;
    let url = w.url.clone();
    let body = event("evt_001", 1200);
    println!("\n==== 2. duplicate delivery is acknowledged but processed once ====");
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(&["whsec_old_7f3a"], T0, body.as_bytes()),
            )
            .body(body.clone()),
        "same event id again",
    )
    .await;
    assert_eq!(r.json()["status"], "duplicate ignored");
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(processed.lock().unwrap().len(), 1);
}

pub async fn attacks_are_rejected(w: &World) {
    let World { c, processed, .. } = w;
    let url = w.url.clone();
    let body = event("evt_001", 1200);
    println!("\n==== 3. attacks are rejected (400, nothing processed) ====");
    let before = processed.lock().unwrap().len();
    let good = event("evt_100", 50);
    let good_sig = sign_header(&["whsec_old_7f3a"], T0, good.as_bytes());
    let tampered = event("evt_100", 5_000_000);
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", &good_sig)
            .body(tampered),
        "ATTACK 1: modified body (amount 50 -> 5000000), original signature",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["status"].as_str()),
        (400, Some("no matching signature"))
    );
    let old_t = T0 - 3600;
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(&["whsec_old_7f3a"], old_t, good.as_bytes()),
            )
            .body(good.clone()),
        "ATTACK 2: replay of a captured request from 1h ago (valid MAC, stale timestamp)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["status"].as_str()),
        (400, Some("timestamp outside tolerance"))
    );
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(&["whsec_old_7f3a"], T0 + 3600, good.as_bytes()),
            )
            .body(good.clone()),
        "ATTACK 2b: timestamp far in the future",
    )
    .await;
    assert_eq!(r.status, 400);
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(&["whsec_attacker_guess"], T0, good.as_bytes()),
            )
            .body(good.clone()),
        "ATTACK 3: signed with the wrong secret",
    )
    .await;
    assert_eq!(r.status, 400);
    let r = call(
        c,
        c.post(&url).body(good.clone()),
        "ATTACK 4a: no signature header",
    )
    .await;
    assert_eq!(r.json()["status"], "missing signature header");
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", "v1=zz")
            .body(good.clone()),
        "ATTACK 4b: garbled header (no timestamp)",
    )
    .await;
    assert_eq!(r.json()["status"], "malformed signature header");
    // moving the timestamp inside the header does not help: it is part of the MAC input
    let forged_t = good_sig.replace("t=1700000000", "t=1700000100");
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", forged_t)
            .body(good.clone()),
        "ATTACK 5: change t= to dodge the window",
    )
    .await;
    assert_eq!(r.status, 400);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        processed.lock().unwrap().len(),
        before,
        "no attack caused processing"
    );
    // within the window, a replay of a delivered event is harmless because of the dedupe table
    let r = call(
        c,
        c.post(&url)
            .header(
                "webhook-signature",
                sign_header(&["whsec_old_7f3a"], T0 + 10, body.as_bytes()),
            )
            .body(body.clone()),
        "replay of evt_001 inside the window: dedupe makes it a no-op",
    )
    .await;
    assert_eq!(r.json()["status"], "duplicate ignored");
}

pub async fn raw_bytes(w: &World) {
    let World { c, srv, .. } = w;
    let url = w.url.clone();
    println!("\n==== 4. why you verify the RAW bytes ====");
    let spaced = "{\"type\": \"invoice.paid\",  \"id\": \"evt_naive\", \"amount\": 7}"; // legit JSON with odd whitespace/order
    let sig = sign_header(&["whsec_old_7f3a"], T0, spaced.as_bytes());
    let r = call(
        c,
        c.post(srv.url("/webhook-naive"))
            .header("webhook-signature", &sig)
            .body(spaced.to_string()),
        "NAIVE receiver (parse -> re-serialize -> verify): rejects a GENUINE delivery",
    )
    .await;
    assert_eq!(r.status, 400);
    let r = call(
        c,
        c.post(&url)
            .header("webhook-signature", &sig)
            .body(spaced.to_string()),
        "raw-bytes receiver: accepts it",
    )
    .await;
    assert_eq!(r.status, 200);
    println!(
        "   (re-serialization also makes `{{\"a\":1,\"a\":2}}`-style duplicate-key tricks invisible to the MAC)"
    );
}
