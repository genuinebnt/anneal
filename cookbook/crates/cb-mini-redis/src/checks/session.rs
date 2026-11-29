//! The demo: a redis-cli style session, then a small throughput table over loopback.

use std::sync::Arc;

use crate::checks::Report;
use crate::checks::bench::{BENCH_WINDOW, bench_ops};
use crate::checks::support::render;
use crate::client::Client;
use crate::clock::SystemClock;
use crate::config::Config;
use crate::protocol::Frame;
use crate::server::start;

pub async fn t_session_and_bench() -> Report {
    let mut out = Report::new();
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    let mut sub = Client::connect(srv.addr).await.unwrap();
    out.push("  --- sample session (redis-cli style) ---".to_string());
    let script: &[&[&str]] = &[
        &["PING"],
        &["SET", "greeting", "hello world"],
        &["GET", "greeting"],
        &["INCR", "visits"],
        &["INCRBY", "visits", "41"],
        &["SET", "session:42", "alice", "EX", "30"],
        &["TTL", "session:42"],
        &["RPUSH", "queue", "job1", "job2", "job3"],
        &["LPOP", "queue"],
        &["LRANGE", "queue", "0", "-1"],
        &["HSET", "user:1", "name", "ada", "age", "36"],
        &["HGETALL", "user:1"],
        &["SADD", "tags", "rust", "redis", "rust"],
        &["SMEMBERS", "tags"],
        &[
            "ZADD",
            "leaderboard",
            "120",
            "ann",
            "95",
            "bob",
            "310",
            "cy",
        ],
        &["ZREVRANGE", "leaderboard", "0", "1", "WITHSCORES"],
        &["ZRANK", "leaderboard", "ann"],
        &["ZINCRBY", "leaderboard", "250", "bob"],
        &["ZRANGEBYSCORE", "leaderboard", "200", "+inf"],
        &["LPUSH", "greeting", "x"],
        &["SUBSCRIBE", "alerts"],
        &["PUBLISH", "alerts", "disk full"],
        &["BLPOP", "empty", "0.1"],
        &["MULTI"],
        &["INCR", "visits"],
        &["GET", "visits"],
        &["EXEC"],
        &["SCAN", "0", "MATCH", "user:*"],
        &["FOO"],
    ];
    for cmd in script {
        let line = cmd
            .iter()
            .map(|w| {
                if w.contains(' ') {
                    format!("{w:?}")
                } else {
                    w.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let r = if cmd[0] == "SUBSCRIBE" {
            sub.cmd(cmd).await.unwrap()
        } else {
            c.cmd(cmd).await.unwrap()
        };
        out.push(format!(
            "  {}> {line}\n  {}",
            srv.addr,
            render(&r, 0).replace('\n', "\n  ")
        ));
        if cmd[0] == "PUBLISH" {
            let m = sub.read_frame().await.unwrap();
            out.push(format!(
                "  (subscriber connection receives)\n  {}",
                render(&m, 0).replace('\n', "\n  ")
            ));
        }
    }
    out.push("  --- throughput (loopback, release build; machine dependent) ---".to_string());
    // warm up, and SET every bench key (1000 of them) so the GET runs below always hit
    let _ = bench_ops(srv.addr, 1, 1000, true, 100, None).await;
    assert_eq!(
        c.cmd(&["EXISTS", "bench:0", "bench:999"]).await.unwrap(),
        Frame::Int(2),
        "warm-up did not set the bench keys"
    );
    // `each` is only a cap per connection: every cell runs for at most BENCH_WINDOW (plus one round trip)
    let w = Some(BENCH_WINDOW);
    for (conns, each, depth, label) in [
        (1, 20_000, 1, "1 conn, no pipelining"),
        (50, 2_000, 1, "50 conns, no pipelining"),
        (1, 100_000, 100, "1 conn, pipeline depth 100"),
    ] {
        let set = bench_ops(srv.addr, conns, each, true, depth, w).await;
        let get = bench_ops(srv.addr, conns, each, false, depth, w).await;
        out.push(format!(
            "  {label:<28} SET {set:>10.0} ops/s   GET {get:>10.0} ops/s"
        ));
    }
    srv.shutdown().await.unwrap();
    out
}
