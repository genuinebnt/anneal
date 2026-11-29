//! Checks of MULTI, EXEC and WATCH, including many clients doing compare-and-set transfers at once.

use tokio::task::JoinSet;

use crate::checks::Report;
use crate::checks::support::{arr, b, mem_server, n};
use crate::client::Client;
use crate::protocol::Frame;

pub async fn t_transactions() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let a = srv.addr;
    let (mut c1, mut c2) = (
        Client::connect(a).await.unwrap(),
        Client::connect(a).await.unwrap(),
    );
    // conflict: another client writes the watched key between WATCH and EXEC
    c1.cmd(&["SET", "balance", "100"]).await.unwrap();
    assert_eq!(c1.cmd(&["WATCH", "balance"]).await.unwrap(), Frame::ok());
    assert_eq!(c2.cmd(&["INCR", "balance"]).await.unwrap(), n(101));
    c1.cmd(&["MULTI"]).await.unwrap();
    assert_eq!(
        c1.cmd(&["SET", "balance", "0"]).await.unwrap(),
        Frame::Simple("QUEUED".into())
    );
    assert_eq!(
        c1.cmd(&["EXEC"]).await.unwrap(),
        Frame::NullArray,
        "EXEC must abort with a nil array"
    );
    assert_eq!(
        c1.cmd(&["GET", "balance"]).await.unwrap(),
        b("101"),
        "nothing from the aborted transaction ran"
    );
    // no conflict: EXEC runs; and the watch is cleared afterwards
    c1.cmd(&["WATCH", "balance"]).await.unwrap();
    c1.cmd(&["MULTI"]).await.unwrap();
    c1.cmd(&["DECRBY", "balance", "1"]).await.unwrap();
    assert_eq!(c1.cmd(&["EXEC"]).await.unwrap(), Frame::Array(vec![n(100)]));
    c2.cmd(&["SET", "balance", "7"]).await.unwrap();
    c1.cmd(&["MULTI"]).await.unwrap();
    c1.cmd(&["INCR", "balance"]).await.unwrap();
    assert_eq!(
        c1.cmd(&["EXEC"]).await.unwrap(),
        Frame::Array(vec![n(8)]),
        "watch was released by the previous EXEC"
    );
    // UNWATCH and DISCARD release the watch; deleting / expiring / FLUSHALL a watched key counts as a change
    for breaker in [
        vec!["DEL", "w"],
        vec!["FLUSHALL"],
        vec!["PEXPIRE", "w", "5000"],
        vec!["APPEND", "w", "x"],
    ] {
        c1.cmd(&["SET", "w", "1"]).await.unwrap();
        c1.cmd(&["WATCH", "w"]).await.unwrap();
        c2.cmd(&breaker).await.unwrap();
        c1.cmd(&["MULTI"]).await.unwrap();
        assert_eq!(
            c1.cmd(&["EXEC"]).await.unwrap(),
            Frame::NullArray,
            "{breaker:?} must dirty the watch"
        );
    }
    c1.cmd(&["WATCH", "w"]).await.unwrap();
    c1.cmd(&["UNWATCH"]).await.unwrap();
    c2.cmd(&["SET", "w", "2"]).await.unwrap();
    c1.cmd(&["MULTI"]).await.unwrap();
    assert_eq!(c1.cmd(&["EXEC"]).await.unwrap(), Frame::Array(vec![]));
    assert!(matches!(
        c1.cmd(&["WATCH", "w"]).await.unwrap(),
        Frame::Simple(_)
    ));
    c1.cmd(&["MULTI"]).await.unwrap();
    assert!(matches!(
        c1.cmd(&["WATCH", "w"]).await.unwrap(),
        Frame::Error(_)
    ));
    c1.cmd(&["DISCARD"]).await.unwrap();
    // optimistic-locking retry loop: 10 clients x 20 transfers each, no lost update whatever the interleaving
    c1.cmd(&["MSET", "from", "1000", "to", "0"]).await.unwrap();
    let mut tasks = JoinSet::new();
    for _ in 0..10 {
        tasks.spawn(async move {
            let (mut c, mut retries) = (Client::connect(a).await.unwrap(), 0u32);
            for _ in 0..20 {
                loop {
                    c.cmd(&["WATCH", "from", "to"]).await.unwrap();
                    let Frame::Bulk(f) = c.cmd(&["GET", "from"]).await.unwrap() else {
                        panic!()
                    };
                    let from: i64 = String::from_utf8(f).unwrap().parse().unwrap();
                    let r = c
                        .pipeline(&[
                            vec!["MULTI".to_string()],
                            vec!["SET".into(), "from".into(), (from - 1).to_string()],
                            vec!["INCR".into(), "to".into()],
                            vec!["EXEC".into()],
                        ])
                        .await
                        .unwrap();
                    if r[3] != Frame::NullArray {
                        break;
                    }
                    retries += 1;
                }
            }
            retries
        });
    }
    let mut retries = 0;
    while let Some(r) = tasks.join_next().await {
        retries += r.unwrap();
    }
    assert_eq!(
        c1.cmd(&["MGET", "from", "to"]).await.unwrap(),
        arr(&["800", "200"])
    );
    srv.shutdown().await.unwrap();
    out.push(format!(
        "  transactions: WATCH conflict aborts (nil), 4 breaker commands dirty the watch, UNWATCH/DISCARD release it; 200 CAS transfers had {retries} aborted attempts, 0 lost updates"
    ));
    out
}
