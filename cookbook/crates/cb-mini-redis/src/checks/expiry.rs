//! Checks of expiry (lazy, active sampling, the background timer, TTL rules) and of SCAN.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::checks::Report;
use crate::checks::support::{mem_server, n};
use crate::client::Client;
use crate::clock::SystemClock;
use crate::config::Config;
use crate::protocol::Frame;
use crate::server::start;

pub async fn t_expiry() -> Report {
    let mut out = Report::new();
    // deterministic: manual clock, one explicit sampling cycle at a time
    let (srv, clock) = mem_server().await;
    let mut c = Client::connect(srv.addr).await.unwrap();
    let cmds: Vec<Vec<String>> = (0..10_000)
        .map(|i| {
            if i % 5 < 3 {
                vec![
                    "SET".into(),
                    format!("e{i}"),
                    "v".into(),
                    "PX".into(),
                    "100".into(),
                ]
            } else if i % 5 == 3 {
                vec![
                    "SET".into(),
                    format!("l{i}"),
                    "v".into(),
                    "PX".into(),
                    "100000".into(),
                ]
            } else {
                vec!["SET".into(), format!("p{i}"), "v".into()]
            }
        })
        .collect();
    c.pipeline(&cmds).await.unwrap();
    assert_eq!(c.info_u64("expired_keys").await, 0);
    clock.advance(200); // 6000 keys are now dead but nobody has touched them
    assert_eq!(
        c.cmd(&["DBSIZE"]).await.unwrap(),
        n(10_000),
        "expired keys linger until touched or sampled (like Redis)"
    );
    assert_eq!(
        c.cmd(&["GET", "e0"]).await.unwrap(),
        Frame::Null,
        "LAZY expiry: the access itself deletes the key"
    );
    assert_eq!(c.cmd(&["DBSIZE"]).await.unwrap(), n(9_999));
    let mut rounds = 0;
    let mut left_expired = 5_999;
    while left_expired > 0 && rounds < 30 {
        let removed = if let Frame::Int(v) = c.cmd(&["DEBUG", "EXPIRE-CYCLE"]).await.unwrap() {
            v
        } else {
            panic!()
        };
        left_expired -= removed;
        rounds += 1;
        if rounds == 1 {
            let frac = left_expired as f64 / (left_expired + 2_000) as f64;
            assert!(
                frac < 0.5,
                "one cycle must cut the garbage from 75% to well below half, got {frac:.2}"
            );
            out.push(format!(
                "    one sampling cycle removed {removed} keys; garbage fraction now {:.1}% (it stops once a 20-key sample is <=25% expired, so this is noisy)",
                frac * 100.0
            ));
        }
    }
    // each cycle stops once a sample looks clean, so the last stragglers survive many cycles; a sweep (SCAN of all TTLs) finishes
    let rest = if let Frame::Int(v) = c.cmd(&["DEBUG", "SWEEP"]).await.unwrap() {
        v
    } else {
        panic!()
    };
    assert_eq!(c.cmd(&["DBSIZE"]).await.unwrap(), n(4_000));
    assert_eq!(c.info_u64("expired_keys").await, 6_000);
    out.push(format!(
        "    {rounds} extra cycles + sweep of {rest}; 6000 expired keys reclaimed, 4000 live keys untouched"
    ));
    srv.shutdown().await.unwrap();

    // real time, real timer: no client ever touches the keys, yet the background cycle reclaims them
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    let cmds: Vec<Vec<String>> = (0..500)
        .map(|i| {
            vec![
                "SET".into(),
                format!("t{i}"),
                "v".into(),
                "PX".into(),
                "60".into(),
            ]
        })
        .collect();
    c.pipeline(&cmds).await.unwrap();
    let t0 = Instant::now();
    c.wait_info("expired_keys", |v| v == 500).await;
    assert_eq!(c.cmd(&["DBSIZE"]).await.unwrap(), n(0));
    out.push(format!(
        "    background cycle reclaimed 500 never-touched keys {:?} after they expired",
        t0.elapsed().saturating_sub(Duration::from_millis(60))
    ));
    // TTL semantics
    c.cmd(&["SET", "s", "v", "EX", "100"]).await.unwrap();
    assert_eq!(
        c.cmd(&["SET", "s", "v2", "KEEPTTL"]).await.unwrap(),
        Frame::ok()
    );
    assert!(matches!(
        c.cmd(&["TTL", "s"]).await.unwrap(),
        Frame::Int(98..=100)
    ));
    c.cmd(&["SET", "s", "v3"]).await.unwrap();
    assert_eq!(
        c.cmd(&["TTL", "s"]).await.unwrap(),
        n(-1),
        "plain SET clears the TTL"
    );
    srv.shutdown().await.unwrap();
    out
}

pub async fn t_scan() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let mut c = Client::connect(srv.addr).await.unwrap();
    let cmds: Vec<Vec<String>> = (0..1000)
        .map(|i| vec!["SET".into(), format!("k{i:04}"), "v".into()])
        .collect();
    c.pipeline(&cmds).await.unwrap();
    let (mut cursor, mut seen, mut iters) = ("0".to_string(), BTreeMap::<String, u32>::new(), 0);
    loop {
        let Frame::Array(r) = c
            .cmd(&["SCAN", &cursor, "COUNT", "7", "MATCH", "k*"])
            .await
            .unwrap()
        else {
            panic!()
        };
        cursor = r[0].text();
        let Frame::Array(keys) = &r[1] else { panic!() };
        keys.iter()
            .for_each(|k| *seen.entry(k.text()).or_default() += 1);
        iters += 1;
        if iters == 20 {
            // mutate while the iteration is in flight: delete some keys, add others
            for i in (0..1000).step_by(3) {
                c.cmd(&["DEL", &format!("k{i:04}")]).await.unwrap();
            }
            c.cmd(&["SET", "zzz-new", "v"]).await.unwrap();
        }
        if cursor == "0" {
            break;
        }
    }
    let must: Vec<String> = (0..1000)
        .filter(|i| i % 3 != 0)
        .map(|i| format!("k{i:04}"))
        .collect();
    assert!(
        must.iter().all(|k| seen.get(k) == Some(&1)),
        "every key present for the whole scan appears exactly once"
    );
    assert!(seen.values().all(|v| *v == 1));
    srv.shutdown().await.unwrap();
    out.push(format!(
        "  scan: {iters} cursor steps with deletes+inserts mid-iteration; all {} stable keys returned exactly once",
        must.len()
    ));
    out
}
