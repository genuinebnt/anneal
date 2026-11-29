//! Sections 7 and 8: active health checks, then retries, passive ejection, timeouts and error mapping.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::SeqCst},
};
use tokio::net::TcpListener;

use super::{Lab, reset_hits, served_by};
use crate::proxy::{new_px, start_proxy};
use crate::strategy::{LeastConn, RoundRobin};
use crate::transcript::call;

/// 7. Active health checks.
pub(crate) async fn active_health_checks(lab: &mut Lab) {
    let c = lab.c.clone();
    let (c1, c2, c3) = (lab.c1.clone(), lab.c2.clone(), lab.c3.clone());
    let px = lab.px.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 7. active health checks ====");
    *px.strat.lock().unwrap() = Arc::new(RoundRobin(AtomicUsize::new(0)));
    c2.up.store(false, SeqCst);
    px.health_round().await;
    assert!(
        px.bs[1].healthy.load(SeqCst),
        "one failed probe is not enough (threshold 2)"
    );
    px.health_round().await;
    assert!(!px.bs[1].healthy.load(SeqCst));
    reset_hits(&[&c1, &c2, &c3]);
    for _ in 0..12 {
        c.get(p("/hc")).send().await.unwrap();
    }
    assert_eq!(
        (
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst),
            c3.hits.load(SeqCst)
        ),
        (6, 0, 6),
        "b2 out of rotation"
    );
    c2.up.store(true, SeqCst);
    px.health_round().await;
    assert!(
        !px.bs[1].healthy.load(SeqCst),
        "recovery also needs 2 good probes"
    );
    px.health_round().await;
    assert!(px.bs[1].healthy.load(SeqCst));
    println!(
        "   b2: healthy -> down after 2 bad probes -> healthy after 2 good probes; traffic 6/0/6 while down"
    );
}

/// 8. Retries, ejection, timeouts and error mapping.
pub(crate) async fn retries_ejection_timeouts(lab: &mut Lab) {
    let s2 = lab.s2.take().expect("b2 is still running");
    let c = lab.c.clone();
    let (c1, c2, c3) = (lab.c1.clone(), lab.c2.clone(), lab.c3.clone());
    let (px, clock) = (lab.px.clone(), lab.clock.clone());
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 8. retries, ejection, timeouts, error mapping ====");
    *px.strat.lock().unwrap() = Arc::new(LeastConn); // deterministic: ties go to b1
    // (a) upstream 503 on an idempotent GET is retried on another backend; the client never sees it
    c1.fail503.store(true, SeqCst);
    reset_hits(&[&c1, &c2, &c3]);
    let r = call(
        &c,
        c.get(p("/flaky")),
        "GET: b1 answers 503 => proxy retries on b2",
    )
    .await;
    assert_eq!(
        (
            r.status,
            served_by(&r).as_str(),
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst)
        ),
        (200, "b2", 1, 1)
    );
    // (b) the same 503 on a POST is passed through: the request may have been processed
    reset_hits(&[&c1, &c2, &c3]);
    let r = call(
        &c,
        c.post(p("/orders")).body("{\"sku\":1}"),
        "POST: b1 answers 503 => NOT retried",
    )
    .await;
    assert_eq!(
        (r.status, c1.hits.load(SeqCst), c2.hits.load(SeqCst)),
        (503, 1, 0)
    );
    c1.fail503.store(false, SeqCst);
    // 500 (an application bug) is never retried, even for GET
    c1.fail500.store(true, SeqCst);
    reset_hits(&[&c1, &c2, &c3]);
    let r = c.get(p("/bug")).send().await.unwrap();
    assert_eq!(
        (
            r.status().as_u16(),
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst)
        ),
        (500, 1, 0)
    );
    c1.fail500.store(false, SeqCst);
    // (c) b1 is slow: GET times out on b1, retried on b2; POST gets 504 and is not retried
    px.timeout_ms.store(300, SeqCst);
    c1.delay_ms.store(900, SeqCst);
    reset_hits(&[&c1, &c2, &c3]);
    let r = call(
        &c,
        c.get(p("/slowget")),
        "GET with a 300ms upstream timeout; b1 takes 900ms",
    )
    .await;
    assert_eq!((r.status, served_by(&r).as_str()), (200, "b2"));
    let r = call(
        &c,
        c.post(p("/slowpost")).body("x"),
        "POST to the slow backend => 504, no retry",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (504, Some("upstream timed out"))
    );
    c1.delay_ms.store(0, SeqCst);
    px.timeout_ms.store(2000, SeqCst);
    // (d) b3 crashes: connect errors are retried for ANY method (nothing was sent); 3 failures eject it
    px.bs[0].healthy.store(false, SeqCst); // steer: b1 out, so b2/b3 alternate by least-conn tie -> b2 first
    s2.stop().await; // b2 dies; its listener is gone => connection refused
    reset_hits(&[&c1, &c2, &c3]);
    let t0 = px.bs[1].tries.load(SeqCst);
    for i in 0..4 {
        let r = if i % 2 == 0 {
            c.get(p("/after-crash")).send().await.unwrap()
        } else {
            c.post(p("/after-crash")).body("{}").send().await.unwrap()
        };
        assert_eq!(
            (
                r.status().as_u16(),
                r.headers()["x-served-by"].to_str().unwrap().to_string()
            ),
            (200, "b3".to_string()),
            "request {i} survived the crash (retry on b3)"
        );
    }
    let tried = px.bs[1].tries.load(SeqCst) - t0;
    println!(
        "   b2 was attempted {tried} times, then ejected for {}s; GET and POST both succeeded via b3",
        px.eject_ms / 1000
    );
    assert_eq!(
        tried, 3,
        "3 consecutive failures => ejected (passive health), requests 4+ never touch it"
    );
    assert!(px.now() < px.bs[1].ejected_until.load(SeqCst));
    clock.fetch_add(30_001, SeqCst);
    let before = px.bs[1].tries.load(SeqCst);
    let r = c.get(p("/probe")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(
        px.bs[1].tries.load(SeqCst),
        before + 1,
        "after the ejection time the proxy tries b2 again (and, still dead, fails over and re-ejects after 3 more failures)"
    );
    // (e) nothing healthy at all => 503 + Retry-After; unreachable single upstream => 502
    for b in &px.bs {
        b.healthy.store(false, SeqCst);
    }
    let r = call(&c, c.get(p("/anything")), "no healthy upstream").await;
    assert_eq!((r.status, r.h("retry-after").as_str()), (503, "5"));
    let dead = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_url = format!("http://{}", dead.local_addr().unwrap());
    drop(dead);
    let px2 = new_px(
        &c,
        &[("ghost", dead_url, 1)],
        Arc::new(RoundRobin(AtomicUsize::new(0))),
        clock.clone(),
    );
    let proxy2 = start_proxy(px2).await;
    let r = call(
        &c,
        c.post(proxy2.url("/x")).body("{}"),
        "single upstream, connection refused",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (502, Some("upstream unreachable"))
    );
    proxy2.stop().await;
}
