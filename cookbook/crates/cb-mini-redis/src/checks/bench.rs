//! The concurrency-model question in miniature: one executor fed by a channel against 16 locked shards, and the
//! load generator for the throughput table. The numbers depend on the machine. Nothing asserts on them.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crossbeam_channel as xc;
use tokio::task::JoinSet;

use crate::checks::Report;
use crate::client::Client;
use crate::clock::Rng;

/// How long each benchmark cell runs. The benchmarks are TIME-BOXED (run for a fixed window, count the ops done)
/// rather than op-boxed (do N ops, time them): ops/s comes out the same, but the run time no longer depends on how
/// busy the machine is. A fixed op count under a loaded CPU (every round trip waits for the scheduler) can take
/// 10x longer and trip the step watchdog. Only the printed numbers vary; nothing asserts on them.
pub(crate) const BENCH_WINDOW: Duration = Duration::from_millis(250);

/// The concurrency-model question in miniature (no sockets, so only the coordination cost is measured).
pub fn bench_models() -> Report {
    let mut out = Report::new();
    const OPS: usize = 100_000; // upper bound per thread; the time window usually ends the run first
    let executor = |threads: usize, batch: usize| -> f64 {
        let (tx, rx) = xc::unbounded::<(Vec<(u64, bool)>, xc::Sender<u64>)>();
        let exec = std::thread::spawn(move || {
            let (mut m, mut acc) = (HashMap::<u64, u64>::new(), 0);
            while let Ok((reqs, reply)) = rx.recv() {
                for (k, w) in reqs {
                    if w {
                        m.insert(k, k);
                    } else {
                        acc += m.get(&k).copied().unwrap_or(0);
                    }
                }
                let _ = reply.send(acc);
            }
        });
        let t0 = Instant::now();
        let deadline = t0 + BENCH_WINDOW;
        let done: usize = std::thread::scope(|s| {
            let workers: Vec<_> = (0..threads)
                .map(|t| {
                    let tx = tx.clone();
                    s.spawn(move || {
                        let (rtx, rrx) = xc::bounded(1);
                        let mut rng = Rng(t as u64 + 1);
                        let mut i = 0;
                        while i < OPS && Instant::now() < deadline {
                            let k = batch.min(OPS - i);
                            let reqs = (0..k)
                                .map(|_| (rng.below(10_000), rng.chance(50)))
                                .collect();
                            tx.send((reqs, rtx.clone())).unwrap();
                            rrx.recv().unwrap();
                            i += k;
                        }
                        i
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).sum()
        });
        drop(tx);
        exec.join().unwrap();
        done as f64 / t0.elapsed().as_secs_f64()
    };
    let sharded = |threads: usize| -> f64 {
        let shards: Vec<parking_lot::Mutex<HashMap<u64, u64>>> =
            (0..16).map(|_| Default::default()).collect();
        let t0 = Instant::now();
        let deadline = t0 + BENCH_WINDOW;
        let done: usize = std::thread::scope(|s| {
            let workers: Vec<_> = (0..threads)
                .map(|t| {
                    let shards = &shards;
                    s.spawn(move || {
                        let mut rng = Rng(t as u64 + 1);
                        let mut i = 0;
                        // check the clock once per 1024 ops: Instant::now() would otherwise dominate a lock+insert
                        while i < OPS && (i % 1024 != 0 || Instant::now() < deadline) {
                            let (k, w) = (rng.below(10_000), rng.chance(50));
                            let mut g = shards[(k % 16) as usize].lock();
                            if w {
                                g.insert(k, k);
                            } else {
                                g.get(&k);
                            }
                            i += 1;
                        }
                        i
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).sum()
        });
        done as f64 / t0.elapsed().as_secs_f64()
    };
    out.push(format!(
        "  {:<44}{:>14}{:>14}",
        "model (ops/s, mixed 50% SET / 50% GET)", "1 thread", "8 threads"
    ));
    out.push(format!(
        "  {:<44}{:>14.0}{:>14.0}",
        "single executor, 1 op per round trip",
        executor(1, 1),
        executor(8, 1)
    ));
    out.push(format!(
        "  {:<44}{:>14.0}{:>14.0}",
        "single executor, 64 ops per round trip",
        executor(1, 64),
        executor(8, 64)
    ));
    out.push(format!(
        "  {:<44}{:>14.0}{:>14.0}",
        "16 shards, one Mutex each",
        sharded(1),
        sharded(8)
    ));
    out
}

/// Ops/s: every connection sends pipelines of `depth` commands until it has sent `each` or the `window` closes
/// (None = no window: always send all `each`), and the total completed is divided by the elapsed time.
/// The last round trip may end after the window.
pub(crate) async fn bench_ops(
    addr: SocketAddr,
    conns: usize,
    each: usize,
    set: bool,
    depth: usize,
    window: Option<Duration>,
) -> f64 {
    let t0 = Instant::now();
    let deadline = window.map(|w| t0 + w);
    let mut tasks = JoinSet::new();
    for t in 0..conns {
        tasks.spawn(async move {
            let mut c = Client::connect(addr).await.unwrap();
            let mut i = 0;
            while i < each && deadline.is_none_or(|d| Instant::now() < d) {
                let k = depth.min(each - i);
                let cmds: Vec<Vec<String>> = (0..k)
                    .map(|j| {
                        let key = format!("bench:{}", (t * 7919 + i + j) % 1000);
                        if set {
                            vec!["SET".into(), key, "value-0123456789".into()]
                        } else {
                            vec!["GET".into(), key]
                        }
                    })
                    .collect();
                c.pipeline(&cmds).await.unwrap();
                i += k;
            }
            i
        });
    }
    let mut done = 0;
    while let Some(r) = tasks.join_next().await {
        done += r.unwrap();
    }
    done as f64 / t0.elapsed().as_secs_f64()
}
