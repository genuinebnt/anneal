//! The public API, used the way a reader would use it: start a server on a loopback port, talk to it with the client,
//! and shut it down cleanly.

use std::sync::Arc;

use mini_redis::{Client, Config, Frame, ManualClock, SystemClock, start};

#[tokio::test(flavor = "multi_thread")]
async fn set_get_and_a_pipeline_over_a_real_socket() {
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    assert_eq!(
        c.cmd(&["SET", "greeting", "hello"]).await.unwrap(),
        Frame::ok()
    );
    assert_eq!(
        c.cmd(&["GET", "greeting"]).await.unwrap(),
        Frame::bulk("hello")
    );
    let replies = c
        .pipeline(&[vec!["INCR", "n"], vec!["INCR", "n"], vec!["GET", "n"]])
        .await
        .unwrap();
    assert_eq!(
        replies,
        vec![Frame::Int(1), Frame::Int(2), Frame::bulk("2")]
    );
    assert_eq!(
        c.cmd(&["LPUSH", "greeting", "x"]).await.unwrap().text(),
        "WRONGTYPE Operation against a key holding the wrong kind of value"
    );
    srv.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manual_clock_drives_expiry_without_sleeping() {
    let clock = ManualClock::new(1_000_000);
    let srv = start(Config::default(), clock.clone()).await.unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    c.cmd(&["SET", "session", "alice", "EX", "30"])
        .await
        .unwrap();
    assert_eq!(c.cmd(&["TTL", "session"]).await.unwrap(), Frame::Int(30));
    clock.advance(30_000);
    assert_eq!(c.cmd(&["GET", "session"]).await.unwrap(), Frame::Null);
    srv.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_command_is_an_error_reply_not_a_closed_connection() {
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let mut c = Client::connect(srv.addr).await.unwrap();
    let Frame::Error(e) = c.cmd(&["FOO"]).await.unwrap() else {
        panic!("FOO should be refused")
    };
    assert!(e.starts_with("ERR unknown command"), "{e}");
    assert_eq!(
        c.cmd(&["PING"]).await.unwrap(),
        Frame::Simple("PONG".into())
    );
    assert_eq!(mini_redis::command_count(), 85);
    srv.shutdown().await.unwrap();
}
