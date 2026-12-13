//! Sections 7 and 8: a semaphore caps the requests in flight (the server's gauge proves it), and a hedged request
//! answers a slow call from a second try.

use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use reqwest::Client;
use serde_json::Value;
use tokio::sync::Semaphore;

use super::World;
use crate::flaky::Beh;

pub async fn load(w: &World) {
    let (base, st) = (&w.base, &w.st);
    let u = |p: &str| format!("{base}{p}");
    println!("\n==== 7. concurrency limit (semaphore) ====");
    let c = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    // `hold` makes the server wait until that many requests are in flight together, so the reading is exact
    let run = |limit: usize| {
        let (c, base) = (c.clone(), base.clone());
        async move {
            let sem = Arc::new(Semaphore::new(limit));
            let mut hs = vec![];
            for _ in 0..12 {
                let (c, base, sem) = (c.clone(), base.clone(), sem.clone());
                hs.push(tokio::spawn(async move {
                    let _p = sem.acquire().await.unwrap();
                    c.get(format!("{base}/gauge?hold={}", limit.min(12)))
                        .send()
                        .await
                        .unwrap()
                        .text()
                        .await
                        .unwrap()
                }));
            }
            for h in hs {
                h.await.unwrap();
            }
        }
    };
    st.max_inflight.store(0, SeqCst);
    st.gate_open.store(false, SeqCst);
    run(3).await;
    println!(
        "   limit 3 -> server saw at most {} concurrent requests",
        st.max_inflight.load(SeqCst)
    );
    assert!(st.max_inflight.load(SeqCst) <= 3);
    assert_eq!(
        st.max_inflight.load(SeqCst),
        3,
        "the limit is reached, never passed"
    );
    st.max_inflight.store(0, SeqCst);
    st.gate_open.store(false, SeqCst);
    run(100).await;
    println!(
        "   no limit -> server saw {} concurrent requests",
        st.max_inflight.load(SeqCst)
    );
    assert!(st.max_inflight.load(SeqCst) > 3);
    assert_eq!(
        st.max_inflight.load(SeqCst),
        12,
        "without a limit all 12 are in flight together"
    );

    println!("\n==== 8. hedged request (tail latency) ====");
    // the first try would take 30 s, so only the hedge can answer in time
    st.script("tail", vec![Beh::Slow(30_000), Beh::Ok]);
    let c = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let first = c.get(u("/s/tail")).send();
    tokio::pin!(first);
    let resp = tokio::select! {
        r = &mut first => r.unwrap(),
        _ = tokio::time::sleep(Duration::from_millis(100)) => { // p95 latency exceeded: send ONE hedge, take whichever answers first
            println!("   no answer after 100ms: sending a hedge request");
            let second = c.get(u("/s/tail")).send();
            tokio::select! { r = &mut first => r.unwrap(), r = second => r.unwrap() }
        }
    };
    assert_eq!(resp.status(), 200);
    assert_eq!(st.count("tail"), 2);
    let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
    assert_eq!(
        body["request_no"], 2,
        "the hedge answered, not the straggler"
    );
    println!(
        "   answered by the hedge (request 2) while the first still hangs (cost: one extra request; hedge ONLY idempotent calls, cap the hedge rate)"
    );
}
