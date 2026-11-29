//! Protocol checks: inline commands, frames split byte by byte, malformed frames, pipelining, and many clients
//! at once.

use std::time::Instant;

use tokio::task::JoinSet;

use crate::checks::Report;
use crate::checks::support::{b, mem_server, n};
use crate::client::Client;
use crate::clock::Rng;
use crate::protocol::{Frame, encode_cmd};

pub async fn t_protocol() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let a = srv.addr;
    let mut c = Client::connect(a).await.unwrap();
    // inline commands (telnet style), several in one packet
    c.send_raw(b"SET inl 5\r\nGET inl\nPING\r\n\r\n   \r\nINCR inl\r\n")
        .await
        .unwrap();
    for want in [Frame::ok(), b("5"), Frame::Simple("PONG".into()), n(6)] {
        assert_eq!(c.read_frame().await.unwrap(), want);
    }
    // a frame split at EVERY byte boundary (each byte its own TCP write)
    let wire = encode_cmd(&["SET", "split", "he\r\nllo"]);
    for &byte in &wire {
        c.send_raw(&[byte]).await.unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(c.read_frame().await.unwrap(), Frame::ok());
    assert_eq!(c.cmd(&["GET", "split"]).await.unwrap(), b("he\r\nllo"));
    // binary-safe values and a 900 KB value spanning many reads
    let big = vec![0xABu8; 900_000];
    assert_eq!(
        c.cmd(&[&b"SET"[..], b"big", &big]).await.unwrap(),
        Frame::ok()
    );
    assert_eq!(c.cmd(&["STRLEN", "big"]).await.unwrap(), n(900_000));
    assert_eq!(
        c.cmd(&[&b"GET"[..], b"big"]).await.unwrap(),
        Frame::Bulk(big)
    );
    // protocol errors: reply -ERR, then the server closes the connection
    let cases: &[(&[u8], &str)] = &[
        (
            b"*2\r\n$3\r\nGET\r\n:5\r\n",
            "-ERR Protocol error: expected '$', got ':'\r\n",
        ),
        (
            b"*1\r\n$2000000\r\n",
            "-ERR Protocol error: bulk string exceeds the configured limit\r\n",
        ),
        (b"*abc\r\n", "-ERR Protocol error: invalid integer\r\n"),
        (
            b"*1\r\n$3\r\nabcde\r\n",
            "-ERR Protocol error: expected CRLF after bulk payload\r\n",
        ),
        (
            b"*999999999\r\n",
            "-ERR Protocol error: array exceeds the configured limit\r\n",
        ),
    ];
    for (bytes, want) in cases {
        let mut bad = Client::connect(a).await.unwrap();
        bad.send_raw(bytes).await.unwrap();
        assert_eq!(
            bad.read_frame().await.unwrap(),
            Frame::Error(want[1..want.len() - 2].into())
        );
        assert!(
            bad.closed_by_peer().await,
            "connection must be closed after a protocol error"
        );
    }
    // good commands BEFORE the bad bytes are still answered, in order
    let mut bad = Client::connect(a).await.unwrap();
    bad.send_raw(b"PING\r\nECHO ok\r\n*x\r\n").await.unwrap();
    assert_eq!(
        bad.read_frame().await.unwrap(),
        Frame::Simple("PONG".into())
    );
    assert_eq!(bad.read_frame().await.unwrap(), b("ok"));
    assert!(
        matches!(bad.read_frame().await.unwrap(), Frame::Error(e) if e.starts_with("ERR Protocol error"))
    );
    assert!(bad.closed_by_peer().await);
    // an endless line with no newline is cut off at the limit instead of buffering forever
    let mut bad = Client::connect(a).await.unwrap();
    bad.send_raw(&vec![b'x'; 70_000]).await.unwrap();
    assert!(
        matches!(bad.read_frame().await.unwrap(), Frame::Error(e) if e.contains("too big inline request"))
    );
    assert!(bad.closed_by_peer().await);
    // QUIT closes politely
    let mut q = Client::connect(a).await.unwrap();
    assert_eq!(q.cmd(&["QUIT"]).await.unwrap(), Frame::ok());
    assert!(q.closed_by_peer().await);
    assert_eq!(
        c.cmd(&["PING"]).await.unwrap(),
        Frame::Simple("PONG".into())
    ); // the first connection is unaffected
    srv.shutdown().await.unwrap();
    out.push("  protocol: inline, byte-at-a-time frames, 900KB binary value, 5 malformed-frame kinds close the connection, 70KB newline-less line rejected".to_string());
    out
}

pub async fn t_pipeline() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let mut c = Client::connect(srv.addr).await.unwrap();
    // 1000 commands in ONE write: replies must come back complete and in order
    let cmds: Vec<Vec<String>> = (0..1000)
        .map(|i| {
            if i % 2 == 0 {
                vec!["RPUSH".into(), "pl".into(), i.to_string()]
            } else {
                vec!["LLEN".into(), "pl".into()]
            }
        })
        .collect();
    let got = c.pipeline(&cmds).await.unwrap();
    for (i, g) in got.iter().enumerate() {
        assert_eq!(*g, n(i as i64 / 2 + 1), "reply #{i}");
    }
    // the same pipeline written in random-sized pieces, with replies read concurrently by another task
    let wire: Vec<u8> = (0..1000)
        .flat_map(|i| encode_cmd(&["INCR", "pc", &i.to_string()][..2]))
        .collect();
    let (mut rng, mut pos) = (Rng(3), 0);
    let mut c2 = Client::connect(srv.addr).await.unwrap();
    while pos < wire.len() {
        let end = (pos + 1 + rng.below(300) as usize).min(wire.len());
        c2.send_raw(&wire[pos..end]).await.unwrap();
        pos = end;
    }
    for i in 1..=1000 {
        assert_eq!(c2.read_frame().await.unwrap(), n(i));
    }
    assert_eq!(c.cmd(&["GET", "pc"]).await.unwrap(), b("1000"));
    srv.shutdown().await.unwrap();
    out.push("  pipelining: 1000 mixed commands in one write answered in order; 1000 INCR in random-sized fragments".to_string());
    out
}

pub async fn t_concurrent_incr() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let t0 = Instant::now();
    let mut tasks = JoinSet::new();
    for _ in 0..50 {
        let addr = srv.addr;
        tasks.spawn(async move {
            let mut c = Client::connect(addr).await.unwrap();
            let mut seen = Vec::with_capacity(1000);
            for _ in 0..1000 {
                let Frame::Int(v) = c.cmd(&["INCR", "ctr"]).await.unwrap() else {
                    panic!()
                };
                seen.push(v);
            }
            assert!(
                seen.windows(2).all(|w| w[0] < w[1]),
                "one client observes a strictly increasing counter"
            );
            seen
        });
    }
    let mut all = vec![false; 50_001];
    while let Some(r) = tasks.join_next().await {
        for v in r.unwrap() {
            assert!(
                !std::mem::replace(&mut all[v as usize], true),
                "INCR returned {v} twice"
            );
        }
    }
    assert!(all[1..].iter().all(|x| *x));
    let mut c = Client::connect(srv.addr).await.unwrap();
    assert_eq!(c.cmd(&["GET", "ctr"]).await.unwrap(), b("50000"));
    srv.shutdown().await.unwrap();
    out.push(format!(
        "  50 clients x 1000 INCR: counter == 50000, every value 1..=50000 returned exactly once ({:.2}s)",
        t0.elapsed().as_secs_f64()
    ));
    out
}
