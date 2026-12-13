//! Sections 1 to 5: retry 5xx with backoff and jitter, honour `Retry-After`, cut a slow answer at the timeout, survive
//! dropped connections and cut bodies, and refuse to retry what may already have happened.

use std::time::Duration;

use super::World;
use crate::flaky::Beh;
use crate::retry::Robust;

pub async fn retries(w: &World) {
    let (base, st) = (&w.base, &w.st);
    let u = |p: &str| format!("{base}{p}");
    println!("==== 1. GET: retry 5xx with exponential backoff + jitter ====");
    st.script(
        "flaky500",
        vec![Beh::Status(500), Beh::Status(503), Beh::Ok],
    );
    let rc = Robust::new(Duration::from_millis(400), true);
    let (r, n) = rc.send("GET", &u("/s/flaky500"), None, None).await;
    assert_eq!((r.unwrap().status, n, st.count("flaky500")), (200, 3, 3));
    let d = rc.delays.lock().unwrap().clone();
    assert!(d[0] <= 100 && d[1] <= 200, "full jitter bounds: {d:?}");

    println!("\n==== 2. 429 with Retry-After is honoured ====");
    st.script("limited", vec![Beh::Rate(2), Beh::Ok]);
    let rc = Robust::new(Duration::from_millis(400), true);
    let (r, n) = rc.send("GET", &u("/s/limited"), None, None).await;
    assert_eq!((r.unwrap().status, n), (200, 2));
    assert!(
        rc.delays.lock().unwrap()[0] >= 2000,
        "waited at least Retry-After (virtual ms)"
    );

    println!("\n==== 3. slow response: per-attempt timeout, then retry ====");
    // the first answer would take 30 s: only the per-attempt timeout (1 s) can end that attempt
    st.script("slow", vec![Beh::Slow(30_000), Beh::Ok]);
    let rc = Robust::new(Duration::from_secs(1), true);
    let (r, n) = rc.send("GET", &u("/s/slow"), None, None).await;
    assert_eq!((r.unwrap().status, n), (200, 2));
    assert_eq!(
        *rc.failures.lock().unwrap(),
        ["timeout"],
        "the slow response was abandoned at the timeout, then retried"
    );

    println!("\n==== 4. dropped connections and truncated bodies ====");
    st.script("dropped", vec![Beh::Drop, Beh::Drop, Beh::Ok]);
    let rc = Robust::new(Duration::from_millis(400), true);
    let (r, n) = rc.send("GET", &u("/s/dropped"), None, None).await;
    assert_eq!((r.unwrap().status, n, st.count("dropped")), (200, 3, 3));
    st.script("trunc", vec![Beh::Trunc, Beh::Ok]);
    let (r, n) = rc.send("GET", &u("/s/trunc"), None, None).await;
    assert_eq!((r.unwrap().status, n), (200, 2));

    println!("\n==== 5. what must NOT be retried ====");
    st.script("pay", vec![Beh::Status(503), Beh::Ok]);
    let rc = Robust::new(Duration::from_millis(400), true);
    let (r, n) = rc
        .send("POST", &u("/s/pay"), Some("{\"amount\":100}"), None)
        .await;
    assert_eq!(
        (r.unwrap().status, n, st.count("pay")),
        (503, 1, 1),
        "bare POST: exactly one attempt"
    );
    st.script("pay_drop", vec![Beh::Drop, Beh::Ok]);
    let (r, n) = rc.send("POST", &u("/s/pay_drop"), Some("{}"), None).await;
    assert!(r.is_err());
    assert_eq!(
        (n, st.count("pay_drop")),
        (1, 1),
        "connection dropped after sending a POST: outcome unknown, do not blindly retry"
    );
    st.script("pay_key", vec![Beh::Drop, Beh::Status(503), Beh::Ok]);
    let (r, n) = rc
        .send("POST", &u("/s/pay_key"), Some("{}"), Some("order-77"))
        .await;
    assert_eq!((r.unwrap().status, n), (200, 3));
    let keys: Vec<_> = st
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.0 == "pay_key")
        .map(|l| l.2.clone())
        .collect();
    assert_eq!(
        keys,
        vec![Some("order-77".to_string()); 3],
        "the SAME key on every attempt lets the server dedupe"
    );
    st.script("put", vec![Beh::Status(503), Beh::Ok]);
    let (r, n) = rc.send("PUT", &u("/s/put"), Some("{}"), None).await;
    assert_eq!(
        (r.unwrap().status, n),
        (200, 2),
        "PUT is idempotent by definition"
    );
    let (r, n) = rc.send("GET", &u("/nothing-here"), None, None).await;
    assert_eq!(
        (r.unwrap().status, n),
        (404, 1),
        "4xx is the caller's fault: no retry"
    );
    st.script("always", vec![Beh::Status(500); 10]);
    let (r, n) = rc.send("GET", &u("/s/always"), None, None).await;
    assert_eq!(
        (r.unwrap().status, n, st.count("always")),
        (500, 4, 4),
        "budget: max_attempts"
    );
}
