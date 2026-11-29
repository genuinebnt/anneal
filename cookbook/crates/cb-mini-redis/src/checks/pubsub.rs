//! Checks of pub/sub: ordering, patterns, subscriber mode and a slow subscriber that gets cut off.

use std::sync::Arc;

use crate::checks::Report;
use crate::checks::support::{b, n};
use crate::client::Client;
use crate::clock::SystemClock;
use crate::config::Config;
use crate::protocol::{Frame, encode_cmd};
use crate::server::start;

pub async fn t_pubsub() -> Report {
    let mut out = Report::new();
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let a = srv.addr;
    // 3 subscribers, one also holds a matching pattern; one publisher, 1000 messages
    let mut subs = Vec::new();
    for i in 0..3 {
        let mut s = Client::connect(a).await.unwrap();
        assert_eq!(
            s.cmd(&["SUBSCRIBE", "news"]).await.unwrap(),
            Frame::Array(vec![b("subscribe"), b("news"), n(1)])
        );
        if i == 2 {
            assert_eq!(
                s.cmd(&["PSUBSCRIBE", "n*"]).await.unwrap(),
                Frame::Array(vec![b("psubscribe"), b("n*"), n(2)])
            );
        }
        subs.push(s);
    }
    let mut p = Client::connect(a).await.unwrap();
    let msgs: Vec<Vec<String>> = (0..1000)
        .map(|i| vec!["PUBLISH".into(), "news".into(), format!("msg{i}")])
        .collect();
    let counts = p.pipeline(&msgs).await.unwrap();
    assert!(
        counts[..1000].iter().all(|c| *c == n(4)),
        "3 channel subscriptions + 1 pattern subscription"
    );
    for (si, s) in subs.iter_mut().enumerate() {
        let mut next = 0;
        let expected = if si == 2 { 2000 } else { 1000 };
        for _ in 0..expected {
            let Frame::Array(f) = s.read_frame().await.unwrap() else {
                panic!()
            };
            match f[0].text().as_str() {
                "message" => assert_eq!(
                    f[2],
                    b(&format!("msg{next}")),
                    "sub {si}: out of order or duplicated"
                ),
                "pmessage" => {
                    assert_eq!(si, 2);
                    assert_eq!(f[3], b(&format!("msg{}", next - 1)));
                }
                other => panic!("unexpected push {other}"),
            }
            if f[0].text() == "message" {
                next += 1;
            }
        }
        // nothing more arrives: exactly once
        s.send_raw(&encode_cmd(&["PING"])).await.unwrap();
        assert_eq!(
            s.read_frame().await.unwrap(),
            Frame::Array(vec![b("pong"), b("")])
        );
    }
    srv.shutdown().await.unwrap();
    // slow subscriber: never reads, queue holds 256 frames, messages are 64 KB: it must be disconnected, others unaffected
    let srv = start(
        Config {
            push_buffer: 256,
            ..Config::default()
        },
        Arc::new(SystemClock),
    )
    .await
    .unwrap();
    let a = srv.addr;
    let mut p = Client::connect(a).await.unwrap();
    let mut lazy = Client::connect(a).await.unwrap();
    lazy.cmd(&["SUBSCRIBE", "firehose"]).await.unwrap();
    let mut healthy = Client::connect(a).await.unwrap();
    healthy.cmd(&["SUBSCRIBE", "firehose"]).await.unwrap();
    let reader = tokio::spawn(async move {
        let mut got = 0;
        while got < 1000 {
            healthy.read_frame().await.unwrap();
            got += 1;
        }
        (got, healthy)
    });
    let payload = "x".repeat(64 * 1024);
    for _ in 0..1000 {
        p.cmd(&["PUBLISH", "firehose", &payload]).await.unwrap();
    }
    let (got, _healthy) = reader.await.unwrap();
    assert_eq!(got, 1000, "the healthy subscriber got every message");
    let kills = p.wait_info("slow_subscriber_disconnects", |v| v >= 1).await;
    assert_eq!(
        p.cmd(&["PUBLISH", "firehose", "again"]).await.unwrap(),
        n(1),
        "only the healthy subscriber is left"
    );
    // the slow client eventually sees the connection die (after draining whatever the kernel buffered)
    let mut dead = false;
    for _ in 0..100_000 {
        match lazy.read_frame().await {
            Ok(_) => {}
            Err(_) => {
                dead = true;
                break;
            }
        }
    }
    assert!(dead, "slow subscriber was not disconnected");
    srv.shutdown().await.unwrap();
    out.push(format!(
        "  pub/sub: 3 subscribers x 1000 msgs in order exactly once (+pattern dup), subscriber mode, slow subscriber cut off (disconnects={kills}) while healthy one got all 1000"
    ));
    out
}
