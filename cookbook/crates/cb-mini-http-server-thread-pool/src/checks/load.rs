//! [12] the load test: the same routes on the thread pool, on a thread per connection and on tokio.

use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use crate::app::build_app;
use crate::checks::Fixture;
use crate::checks::{check, check_no_smuggling};
use crate::client::{Client, load_test};
use crate::metrics::metric_value;
use crate::server::{Mode, Server, test_cfg};
use crate::tokio_server::start_tokio;

pub fn load_comparison(fx: &Fixture) {
    let (public, ctl) = (fx.public.as_path(), &fx.ctl);
    // ---- 12. load test and comparison
    println!(
        "\n[12] load test: 32 clients x 800 requests, persistent connections, same routes, three servers"
    );
    let (clients, per) = (32, 800);
    let mut reports = Vec::new();
    let mut cfg = test_cfg();
    cfg.workers = 32;
    cfg.queue_cap = 64;
    let pool = Server::start(cfg.clone(), build_app(public, ctl.clone())).unwrap();
    reports.push(load_test(
        "thread pool (32 workers)",
        pool.addr,
        clients,
        per,
    ));
    let pool_metrics = Client::connect(pool.addr).get("/metrics").text();
    let rep = pool.shutdown();
    check(
        "pool shut down cleanly after the load",
        rep.live_threads == 0,
    );
    cfg.mode = Mode::PerConn;
    let per_conn = Server::start(cfg, build_app(public, ctl.clone())).unwrap();
    reports.push(load_test(
        "thread per connection",
        per_conn.addr,
        clients,
        per,
    ));
    check(
        "thread-per-connection shut down cleanly",
        per_conn.shutdown().live_threads == 0,
    );
    let tk = start_tokio(build_app(public, ctl.clone()), test_cfg().limits);
    reports.push(load_test(
        "tokio (4 threads), same parser/router",
        tk.addr,
        clients,
        per,
    ));
    let tk_accepted = tk.app.metrics.accepted.load(SeqCst);
    check_no_smuggling("tokio", tk.addr);
    tk.rt.shutdown_timeout(Duration::from_secs(2));
    println!(
        "  {:<40} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "server", "req/s", "p50 us", "p90 us", "p99 us", "max us", "ok"
    );
    for r in &reports {
        println!(
            "  {:<40} {:>9.0} {:>9} {:>9} {:>9} {:>9} {:>6}/{}",
            r.name,
            r.rps(),
            r.hist.quantile(0.5),
            r.hist.quantile(0.9),
            r.hist.quantile(0.99),
            r.hist.quantile(1.0),
            r.ok,
            r.total
        );
    }
    println!(
        "  pool server saw: accepted={:?} requests={:?} (one connection per client, {} total requests)",
        metric_value(&pool_metrics, "http_connections_accepted_total"),
        metric_value(&pool_metrics, "http_requests_total"),
        clients * per
    );
    for r in &reports {
        check(
            &format!(
                "{}: all {} requests succeeded with correct bodies",
                r.name, r.total
            ),
            r.ok == r.total && r.total >= 10_000 && r.hist.count() == r.total,
        );
    }
    check(
        "persistent connections: one accept per client (+1 for the /metrics client)",
        metric_value(&pool_metrics, "http_connections_accepted_total") == Some(33)
            && tk_accepted == 32,
    );
    println!(
        "  (numbers are machine- and run-dependent: blocking threads are competitive at 32 connections; the event loop wins when idle connections number in the thousands)"
    );
}
