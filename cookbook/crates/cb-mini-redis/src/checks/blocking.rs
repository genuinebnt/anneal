//! Checks of the blocking pops: FIFO order of waiters, timeouts, a pipeline that resumes in order, shutdown.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::checks::Report;
use crate::checks::support::{arr, b, n};
use crate::client::Client;
use crate::clock::SystemClock;
use crate::config::Config;
use crate::protocol::{Frame, encode_cmd};
use crate::server::start;

pub async fn t_blocking() -> Report {
    let mut out = Report::new();
    let srv = start(Config::default(), Arc::new(SystemClock))
        .await
        .unwrap();
    let a = srv.addr;
    let mut ctl = Client::connect(a).await.unwrap();
    // five clients block on the same list, one at a time so their arrival order is known
    let mut waiters = Vec::new();
    for i in 0..5u64 {
        waiters.push(tokio::spawn(async move {
            let mut c = Client::connect(a).await.unwrap();
            (i, c.cmd(&["BLPOP", "q", "5"]).await.unwrap())
        }));
        ctl.wait_info("blocked_clients", |v| v == i + 1).await;
    }
    assert_eq!(
        ctl.cmd(&["RPUSH", "q", "a", "b", "c", "d", "e"])
            .await
            .unwrap(),
        n(5)
    );
    for w in waiters {
        let (i, reply) = w.await.unwrap();
        assert_eq!(
            reply,
            arr(&["q", ["a", "b", "c", "d", "e"][i as usize]]),
            "waiter {i} must be served in arrival order"
        );
    }
    assert_eq!(ctl.cmd(&["LLEN", "q"]).await.unwrap(), n(0));
    // BRPOP takes from the tail; multi-key BLPOP returns the key that fired
    let w = tokio::spawn(async move {
        Client::connect(a)
            .await
            .unwrap()
            .cmd(&["BRPOP", "x", "y", "5"])
            .await
            .unwrap()
    });
    ctl.wait_info("blocked_clients", |v| v == 1).await;
    ctl.cmd(&["RPUSH", "y", "1", "2"]).await.unwrap();
    assert_eq!(w.await.unwrap(), arr(&["y", "2"]));
    // timeout: nil after about the requested time
    let t0 = Instant::now();
    assert_eq!(
        ctl.cmd(&["BLPOP", "nokey", "0.3"]).await.unwrap(),
        Frame::NullArray
    );
    let el = t0.elapsed();
    assert!(
        el >= Duration::from_millis(280) && el < Duration::from_secs(3),
        "timeout took {el:?}"
    );
    // a pipelined command AFTER a blocking one waits for it: replies stay in order
    let w = tokio::spawn(async move {
        let mut c = Client::connect(a).await.unwrap();
        c.pipeline(&[vec!["BLPOP", "pq", "5"], vec!["PING"], vec!["GET", "after"]])
            .await
            .unwrap()
    });
    ctl.wait_info("blocked_clients", |v| v == 1).await;
    ctl.cmd(&["SET", "after", "yes"]).await.unwrap(); // must NOT be visible to the paused batch before it resumes... it is: later reads see it
    ctl.cmd(&["RPUSH", "pq", "item"]).await.unwrap();
    assert_eq!(
        w.await.unwrap(),
        vec![arr(&["pq", "item"]), Frame::Simple("PONG".into()), b("yes")]
    );
    // a client that disconnects while blocked must not swallow the next element
    let ghost = Client::connect(a).await.unwrap();
    let mut ghost = ghost;
    ghost
        .send_raw(&encode_cmd(&["BLPOP", "dq", "0"]))
        .await
        .unwrap();
    ctl.wait_info("blocked_clients", |v| v == 1).await;
    drop(ghost);
    ctl.wait_info("blocked_clients", |v| v == 0).await;
    ctl.cmd(&["RPUSH", "dq", "x"]).await.unwrap();
    assert_eq!(ctl.cmd(&["LLEN", "dq"]).await.unwrap(), n(1));
    // inside MULTI a blocking pop never blocks
    let r = ctl
        .pipeline(&[vec!["MULTI"], vec!["BLPOP", "empty", "0"], vec!["EXEC"]])
        .await
        .unwrap();
    assert_eq!(r[2], Frame::Array(vec![Frame::NullArray]));
    // graceful shutdown with a client parked in BLPOP 0 must not hang
    let mut parked = Client::connect(a).await.unwrap();
    parked
        .send_raw(&encode_cmd(&["BLPOP", "forever", "0"]))
        .await
        .unwrap();
    ctl.wait_info("blocked_clients", |v| v == 1).await;
    let t0 = Instant::now();
    srv.shutdown().await.unwrap();
    assert!(parked.closed_by_peer().await);
    out.push(format!(
        "  blocking: 5 BLPOP waiters served FIFO, BRPOP/multi-key, 0.3s timeout took {el:?}, pipeline resumes in order, ghost waiter skipped, shutdown with a parked client {:?}",
        t0.elapsed()
    ));
    out
}
