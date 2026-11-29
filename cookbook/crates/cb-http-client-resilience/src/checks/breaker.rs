//! Section 6: the circuit breaker opens after three failures, fails fast without touching the server, lets exactly one
//! probe through after the reset time, and closes again when the service has recovered.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::Duration;

use reqwest::Client;

use super::World;
use crate::flaky::Beh;
use crate::retry::{BState, Breaker};

pub async fn breaker(w: &World) {
    let (base, st) = (&w.base, &w.st);
    let u = |p: &str| format!("{base}{p}");
    println!("\n==== 6. circuit breaker ====");
    st.script(
        "svc",
        vec![
            Beh::Status(500),
            Beh::Status(500),
            Beh::Status(500),
            Beh::Status(500),
            Beh::Ok,
            Beh::Ok,
        ],
    );
    let clock = Arc::new(AtomicU64::new(0));
    let br = Breaker::new(3, 10_000, clock.clone());
    let c = Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(400))
        .build()
        .unwrap();
    let guarded = |label: &'static str| {
        let (br, c, url) = (&br, &c, u("/s/svc"));
        async move {
            if !br.allow() {
                println!(
                    "   [{label}] circuit {:?}: failing fast, no request sent",
                    br.state()
                );
                return Err("circuit open");
            }
            let ok = c
                .get(&url)
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false);
            br.record(ok);
            println!(
                "   [{label}] server said {}; circuit now {:?}",
                if ok { "OK" } else { "500" },
                br.state()
            );
            if ok { Ok(()) } else { Err("upstream failed") }
        }
    };
    for i in 1..=3 {
        assert_eq!(
            guarded(["call 1", "call 2", "call 3"][i - 1]).await,
            Err("upstream failed")
        );
    }
    assert_eq!(br.state(), BState::Open(10_000));
    for l in ["call 4", "call 5"] {
        assert_eq!(guarded(l).await, Err("circuit open"));
    }
    assert_eq!(
        st.count("svc"),
        3,
        "open circuit: the failing service was NOT hit again"
    );
    clock.store(10_000, SeqCst);
    assert_eq!(guarded("probe 1").await, Err("upstream failed")); // half-open probe still fails -> re-open
    assert!(matches!(br.state(), BState::Open(20_000)));
    assert_eq!(st.count("svc"), 4);
    assert_eq!(guarded("call 6").await, Err("circuit open"));
    clock.store(20_000, SeqCst);
    assert_eq!(guarded("probe 2").await, Ok(())); // service recovered
    assert_eq!(br.state(), BState::Closed(0));
    assert_eq!(guarded("call 7").await, Ok(()));
    assert_eq!(st.count("svc"), 6);
}
