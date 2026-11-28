//! The demo: run every check, print what each one found, then a sample session and a throughput table. A check that
//! fails panics, and the binary exits with an error.

use std::future::Future;
use std::time::{Duration, Instant};

use mini_redis::checks::{self, Report};

/// A HANG detector, not a speed check: a deadlocked step fails with its name instead of running forever. It must sit
/// far above the slowest honest run, because a step's wall time grows with CPU load and disk contention (the AOF step
/// makes about a hundred fsyncs, F_FULLFSYNC on macOS, and restarts the server ~60 times: 2 s idle, up to ~18 s seen on
/// a loaded machine). Benchmarks are time-boxed instead (BENCH_WINDOW), so they never get near it.
const STEP_WATCHDOG: Duration = Duration::from_secs(60);

async fn step<F: Future<Output = Report>>(name: &str, f: F) {
    println!("== {name}");
    let t0 = Instant::now();
    let Ok(report) = tokio::time::timeout(STEP_WATCHDOG, f).await else {
        panic!("step '{name}' timed out");
    };
    for line in report {
        println!("{line}");
    }
    println!("   ({:.2}s)", t0.elapsed().as_secs_f64());
}

#[tokio::main]
async fn main() {
    let t0 = Instant::now();
    println!(
        "mini redis: {} commands, concurrency model = ONE executor thread fed by a channel\n",
        mini_redis::command_count()
    );
    step("glob matcher", async { checks::t_glob() }).await;
    step("skip list sorted set", async { checks::t_skiplist() }).await;
    step("RESP parser", async { checks::t_resp_parser() }).await;
    step("regressions", async { checks::t_regressions() }).await;
    step(
        "shutdown reports a failed fsync",
        checks::t_server_shutdown_failure(),
    )
    .await;
    step("golden transcripts", checks::t_golden()).await;
    step(
        "protocol errors, inline, partial frames",
        checks::t_protocol(),
    )
    .await;
    step("pipelining", checks::t_pipeline()).await;
    step(
        "model test: server vs reference model (20k random commands per type)",
        async {
            let mut out = Report::new();
            for (i, kind) in ["str", "list", "hash", "set", "zset", "keys"]
                .into_iter()
                .enumerate()
            {
                let (nonnull, errors) = checks::model_run(kind, 1000 + i as u64, 20_000).await;
                out.push(format!("  {kind:<5} 20000 commands match the model ({nonnull} non-nil replies, {errors} error replies)"));
            }
            out
        },
    )
    .await;
    step("expiry: lazy + active sampling", checks::t_expiry()).await;
    step("SCAN", checks::t_scan()).await;
    step("50 clients x 1000 INCR", checks::t_concurrent_incr()).await;
    step("blocking pops", checks::t_blocking()).await;
    step("transactions: MULTI/EXEC/WATCH", checks::t_transactions()).await;
    step("pub/sub", checks::t_pubsub()).await;
    step(
        "AOF: replay, rewrite, crash recovery, fsync policies",
        checks::t_aof(),
    )
    .await;
    step("RDB snapshot", checks::t_rdb()).await;
    step("concurrency models", async {
        tokio::task::spawn_blocking(checks::bench_models)
            .await
            .unwrap()
    })
    .await;
    step("session + throughput", checks::t_session_and_bench()).await;
    println!("\nall checks passed in {:.1}s", t0.elapsed().as_secs_f64());
}
