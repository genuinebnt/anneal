//! [8] keep-alive (reuse, max requests, the idle and request timeouts, a client that drips bytes) and [11] graceful
//! shutdown with a request in flight.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::atomic::Ordering::SeqCst;
use std::thread;
use std::time::{Duration, Instant};

use crate::app::build_app;
use crate::checks::Fixture;
use crate::checks::{check, drip_until, new_ctl, wait_until};
use crate::client::Client;
use crate::metrics::metric_value;
use crate::server::{Mode, Server, test_cfg};

pub fn keep_alive(fx: &Fixture) {
    let (public, ctl) = (fx.public.as_path(), &fx.ctl);
    // ---- 8. keep-alive: reuse, max requests, idle timeout
    println!("\n[8] keep-alive");
    let mut cfg = test_cfg();
    cfg.max_requests_per_conn = 100;
    cfg.idle_timeout = Duration::from_millis(250);
    let srv = Server::start(cfg, build_app(public, ctl.clone())).unwrap();
    let mut c = Client::connect(srv.addr);
    for i in 0..50 {
        assert_eq!(c.get(&format!("/echo/{i}")).status, 200);
    }
    let text = c.get("/metrics").text();
    println!(
        "  51 requests on one connection: accepted={} requests={} reused={}",
        srv.metrics().accepted.load(SeqCst),
        srv.metrics().requests.load(SeqCst),
        srv.metrics().reused.load(SeqCst)
    );
    check(
        "keep-alive: 51 requests, exactly 1 accept",
        srv.metrics().accepted.load(SeqCst) == 1
            && metric_value(&text, "http_requests_total") == Some(50)
            && srv.metrics().reused.load(SeqCst) == 51 - 1,
    );
    let mut last_conn_hdr = String::new();
    let mut reconnects = 0;
    for i in 51..=105 {
        let r = c.get(&format!("/echo/{i}"));
        assert_eq!(r.status, 200);
        last_conn_hdr = r.header("connection").unwrap_or("").to_string();
        if last_conn_hdr == "close" {
            check(
                "server announces Connection: close on the 100th request",
                i == 99,
            );
            assert!(c.closed_by_peer());
            c = Client::connect(srv.addr);
            reconnects += 1;
        }
    }
    check(
        "max_requests_per_conn forces exactly one reconnect (2 accepts total)",
        reconnects == 1
            && srv.metrics().accepted.load(SeqCst) == 2
            && last_conn_hdr == "keep-alive",
    );
    let t = Instant::now();
    check(
        "idle keep-alive connection is closed by the server",
        c.closed_by_peer(),
    );
    let waited = t.elapsed();
    println!("  idle connection closed after {waited:?} (idle_timeout 250 ms)");
    check(
        "idle close is not earlier than the timeout and is counted",
        waited >= Duration::from_millis(150) && srv.metrics().idle_closed.load(SeqCst) >= 1,
    );
    // slow-loris: half a request and then silence
    let mut cfg = test_cfg();
    cfg.request_timeout = Duration::from_millis(300);
    let srv_slow = Server::start(cfg, build_app(public, ctl.clone())).unwrap();
    let mut sl = Client::connect(srv_slow.addr);
    sl.send(b"GET /hello HTTP/1.1\r\nHost: t\r\nX-Slow: ");
    let r = sl.read_response(false).unwrap();
    println!("  half a request then silence -> {}", r.status);
    check(
        "slow-loris: 408 Request Timeout then close",
        r.status == 408 && sl.closed_by_peer(),
    );
    drop((c, sl));
    srv.shutdown();
    // after an error response, a client that keeps sending must not keep the worker in the lingering close
    let srv = Server::start(test_cfg(), build_app(public, ctl.clone())).unwrap();
    let mut dripper = Client::connect(srv.addr);
    dripper.send(b"BOGUS\r\n\r\n");
    let mut got = Vec::new();
    check(
        "lingering close ends although the client keeps sending",
        drip_until(&mut dripper, &mut got, |g| {
            g.starts_with(b"HTTP/1.1 400") && srv.metrics().active.load(SeqCst) == 0
        }),
    );
    drop(dripper);
    srv.shutdown();
    // a client that never goes quiet must meet the same deadline
    let partial = b"GET /hello HTTP/1.1\r\nHost: t\r\nX-Drip: ";
    let mut dripper = Client::connect(srv_slow.addr);
    dripper.send(partial);
    let mut got = Vec::new();
    check(
        "a client that keeps dripping bytes still gets 408",
        drip_until(&mut dripper, &mut got, |g| g.starts_with(b"HTTP/1.1 408")),
    );
    drop(dripper);
    wait_until("no active connection", || {
        srv_slow.metrics().active.load(SeqCst) == 0
    });
    let mut dripper = Client::connect(srv_slow.addr);
    dripper.send(partial);
    wait_until("the dripper has a worker", || {
        srv_slow.metrics().active.load(SeqCst) == 1
    });
    let stopper = thread::spawn(move || srv_slow.shutdown());
    check(
        "shutdown returns while a client is still dripping",
        drip_until(&mut dripper, &mut Vec::new(), |_| stopper.is_finished()),
    );
    stopper.join().expect("shutdown thread");
}

pub fn graceful_shutdown(fx: &Fixture) {
    let (public, ctl) = (fx.public.as_path(), &fx.ctl);
    // ---- 11. graceful shutdown with work in flight
    println!("\n[11] graceful shutdown");
    let srv = Server::start(test_cfg(), build_app(public, ctl.clone())).unwrap();
    let addr = srv.addr;
    let mut idle = Client::connect(addr);
    assert_eq!(idle.get("/hello").status, 200); // now an idle keep-alive connection pinned to a worker
    let mut inflight = Client::connect(addr);
    inflight.send(b"GET /slow HTTP/1.1\r\nHost: t\r\n\r\n");
    fx.slow_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("handler started");
    let rep = srv.shutdown(); // called while /slow is executing
    let r = inflight.read_response(false).unwrap();
    println!(
        "  in-flight request finished after shutdown began: {} {:?} connection={:?}",
        r.status,
        r.text(),
        r.header("connection")
    );
    check(
        "in-flight request completed with Connection: close",
        r.status == 200 && r.text() == "slow done" && r.header("connection") == Some("close"),
    );
    check(
        "idle keep-alive connection was closed",
        idle.closed_by_peer(),
    );
    check(
        "listener is closed: new connections are refused",
        TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_err(),
    );
    println!(
        "  shutdown took {:?}, joined {} workers, live threads {}",
        rep.elapsed, rep.workers_joined, rep.live_threads
    );
    check(
        "all server threads have exited",
        rep.live_threads == 0 && rep.workers_joined == 8,
    );

    // new connections must be refused while a request is still being handled, not only afterwards
    for mode in [Mode::Pool, Mode::PerConn] {
        let (ctl3, _rx3) = new_ctl();
        let mut cfg = test_cfg();
        cfg.mode = mode;
        let srv = Server::start(cfg, build_app(public, ctl3.clone())).unwrap();
        let addr = srv.addr;
        let mut held = Client::connect(addr);
        held.send(b"GET /block HTTP/1.1\r\nHost: t\r\n\r\n");
        wait_until("the request is inside /block", || {
            ctl3.gate.entered.load(SeqCst) == 1
        });
        let stopper = thread::spawn(move || srv.shutdown());
        // `ConnectionRefused` exactly: a listener that is open but no longer accepting fills its backlog,
        // and then connects time out, which would look like success to a check for any error
        wait_until("new connections refused during shutdown", || {
            matches!(
                TcpStream::connect_timeout(&addr, Duration::from_millis(200)),
                Err(e) if e.kind() == ErrorKind::ConnectionRefused
            )
        });
        check(
            &format!("{mode:?}: connects are refused while a request is still in flight"),
            !stopper.is_finished(),
        );
        ctl3.gate.open();
        assert_eq!(held.read_response(false).unwrap().text(), "released");
        stopper.join().expect("shutdown thread");
    }
}
