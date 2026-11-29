//! The differential check: the same five programs run on tokio and on this runtime, and must agree.

use std::time::Duration;

use crate::checks::Report;
use crate::checks::io::{echo_client, echo_conn, payload};
use crate::combinators::{Either, select2, yield_now};
use crate::context::spawn;
use crate::join::JoinError;
use crate::multi_thread::Runtime;
use crate::net::TcpListener;
use crate::sync::mpsc::mpsc_channel;
use crate::time::{sleep, timeout};

fn mine_fanout(rt: &Runtime) -> u64 {
    rt.block_on(async {
        let hs: Vec<_> = (0..1000u64)
            .map(|i| {
                spawn(async move {
                    for _ in 0..3 {
                        yield_now().await;
                    }
                    i * i
                })
            })
            .collect();
        let mut s = 0;
        for h in hs {
            s += h.await.unwrap();
        }
        s
    })
}
async fn tokio_fanout() -> u64 {
    let hs: Vec<_> = (0..1000u64)
        .map(|i| {
            tokio::spawn(async move {
                for _ in 0..3 {
                    tokio::task::yield_now().await;
                }
                i * i
            })
        })
        .collect();
    let mut s = 0;
    for h in hs {
        s += h.await.unwrap();
    }
    s
}
fn mine_pipeline(rt: &Runtime) -> (u64, u64) {
    rt.block_on(async {
        let (tx, mut rx) = mpsc_channel::<u64>(8);
        for p in 0..4u64 {
            let tx = tx.clone();
            spawn(async move {
                for i in 0..500 {
                    tx.send(p * 1000 + i).await.unwrap();
                }
            });
        }
        drop(tx);
        let (mut c, mut s) = (0, 0);
        while let Some(v) = rx.recv().await {
            c += 1;
            s += v;
        }
        (c, s)
    })
}
async fn tokio_pipeline() -> (u64, u64) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<u64>(8);
    for p in 0..4u64 {
        let tx = tx.clone();
        tokio::spawn(async move {
            for i in 0..500 {
                tx.send(p * 1000 + i).await.unwrap();
            }
        });
    }
    drop(tx);
    let (mut c, mut s) = (0, 0);
    while let Some(v) = rx.recv().await {
        c += 1;
        s += v;
    }
    (c, s)
}
fn mine_time(rt: &Runtime) -> (Option<i32>, bool, &'static str) {
    rt.block_on(async {
        let a = timeout(Duration::from_secs(5), async { 7 }).await.ok();
        let b = timeout(Duration::from_millis(5), sleep(Duration::from_secs(30)))
            .await
            .is_err();
        let c = match select2(
            sleep(Duration::from_millis(2)),
            sleep(Duration::from_secs(30)),
        )
        .await
        {
            Either::Left(()) => "fast",
            Either::Right(()) => "slow",
        };
        (a, b, c)
    })
}
async fn tokio_time() -> (Option<i32>, bool, &'static str) {
    use tokio::time::{sleep, timeout};
    let a = timeout(Duration::from_secs(5), async { 7 }).await.ok();
    let b = timeout(Duration::from_millis(5), sleep(Duration::from_secs(30)))
        .await
        .is_err();
    let c = tokio::select! { _ = sleep(Duration::from_millis(2)) => "fast", _ = sleep(Duration::from_secs(30)) => "slow" };
    (a, b, c)
}
fn mine_panic(rt: &Runtime) -> (bool, String) {
    rt.block_on(async {
        match spawn(async {
            if true {
                panic!("boom")
            }
        })
        .await
        {
            Err(JoinError::Panic(m)) => (true, m),
            _ => (false, String::new()),
        }
    })
}
async fn tokio_panic() -> (bool, String) {
    match tokio::spawn(async {
        if true {
            panic!("boom")
        }
    })
    .await
    {
        Err(e) if e.is_panic() => (
            true,
            e.into_panic().downcast_ref::<&str>().unwrap().to_string(),
        ),
        _ => (false, String::new()),
    }
}
fn mine_echo(rt: &Runtime) -> (u64, u64) {
    rt.block_on(async {
        let l = TcpListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = l.local_addr().unwrap();
        let srv = spawn(async move {
            let mut hs = Vec::new();
            for _ in 0..4 {
                hs.push(spawn(echo_conn(l.accept().await.unwrap().0)));
            }
            let mut t = 0;
            for h in hs {
                t += h.await.unwrap().unwrap();
            }
            t
        });
        let cs: Vec<_> = (0..4)
            .map(|i| spawn(echo_client(addr, i, 50_000)))
            .collect();
        let mut c = 0;
        for h in cs {
            c += h.await.unwrap().unwrap();
        }
        (srv.await.unwrap(), c)
    })
}
async fn tokio_echo() -> (u64, u64) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let mut hs = Vec::new();
        for _ in 0..4 {
            let (mut s, _) = l.accept().await.unwrap();
            hs.push(tokio::spawn(async move {
                let (mut r, mut w) = s.split();
                let (mut buf, mut t) = (vec![0u8; 16 * 1024], 0u64);
                loop {
                    let n = r.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    w.write_all(&buf[..n]).await.unwrap();
                    t += n as u64;
                }
                t
            }));
        }
        let mut t = 0;
        for h in hs {
            t += h.await.unwrap();
        }
        t
    });
    let cs: Vec<_> = (0..4)
        .map(|i| {
            tokio::spawn(async move {
                let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
                let (mut r, mut w) = s.split();
                let data = payload(i, 50_000);
                let wr = async {
                    w.write_all(&data).await.unwrap();
                    w.shutdown().await.unwrap();
                };
                let mut got = vec![0u8; 50_000];
                let rd = async { r.read_exact(&mut got).await.unwrap() };
                tokio::join!(wr, rd);
                assert!(got == data);
                50_000u64
            })
        })
        .collect();
    let mut c = 0;
    for h in cs {
        c += h.await.unwrap();
    }
    (srv.await.unwrap(), c)
}
pub fn t_differential(rep: &mut Report) {
    let rt = Runtime::new(4);
    let trt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let (m, t) = (mine_fanout(&rt), trt.block_on(tokio_fanout()));
    assert_eq!(m, t);
    let (m2, t2) = (mine_pipeline(&rt), trt.block_on(tokio_pipeline()));
    assert_eq!(m2, t2);
    let (m3, t3) = (mine_time(&rt), trt.block_on(tokio_time()));
    assert_eq!(m3, t3);
    let (m4, t4) = (mine_panic(&rt), trt.block_on(tokio_panic()));
    assert_eq!(m4, t4);
    let (m5, t5) = (mine_echo(&rt), trt.block_on(tokio_echo()));
    assert_eq!(m5, t5);
    drop(trt);
    rep.add(
        "differential vs tokio",
        format!(
            "5 programs identical: fanout={m} pipeline={m2:?} time={m3:?} panic={m4:?} echo={m5:?}"
        ),
    );
}
