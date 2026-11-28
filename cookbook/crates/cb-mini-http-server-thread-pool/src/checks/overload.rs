//! [9] a saturated pool sheds load with `503 Retry-After`, and [10] a panicking handler costs the pool no worker.

use std::io::Read;
use std::sync::atomic::Ordering::SeqCst;
use std::thread;
use std::time::Duration;

use crate::app::build_app;
use crate::checks::Fixture;
use crate::checks::{check, new_ctl, wait_until};
use crate::client::Client;
use crate::server::{Server, test_cfg};

pub fn saturation(fx: &Fixture) {
    let public = fx.public.as_path();
    // ---- 9. saturation: bounded queue -> 503
    println!("\n[9] saturation: 2 workers, queue of 2, handlers blocked on a gate");
    let (ctl2, _rx2) = new_ctl();
    let mut cfg = test_cfg();
    cfg.workers = 2;
    cfg.queue_cap = 2;
    cfg.reject_linger = Duration::from_secs(5); // far longer than the pauses below, so a slow machine still passes
    let srv = Server::start(cfg, build_app(public, ctl2.clone())).unwrap();
    let mut busy: Vec<Client> = (0..2).map(|_| Client::connect(srv.addr)).collect();
    for b in busy.iter_mut() {
        b.send(b"GET /block HTTP/1.1\r\nHost: t\r\n\r\n");
    }
    wait_until("both workers inside /block", || {
        ctl2.gate.entered.load(SeqCst) == 2
    });
    let mut queued: Vec<Client> = (0..2).map(|_| Client::connect(srv.addr)).collect();
    for q in queued.iter_mut() {
        q.send(b"GET /echo/queued HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n");
    }
    wait_until("two connections waiting in the queue", || {
        srv.metrics().queued.load(SeqCst) == 2
    });
    let mut shed = Client::connect(srv.addr);
    let r = shed.read_response(false).unwrap();
    println!(
        "  5th connection -> {} Retry-After={:?} body={:?}",
        r.status,
        r.header("retry-after"),
        r.text().trim()
    );
    check(
        "saturated pool sheds load: 503 + Retry-After",
        r.status == 503 && r.header("retry-after") == Some("1"),
    );
    check(
        "rejection is counted",
        srv.metrics().rejected.load(SeqCst) == 1,
    );
    let mut late = Client::connect(srv.addr);
    wait_until("the late sender is refused", || {
        srv.metrics().rejected.load(SeqCst) == 2
    });
    // The pauses only give a server that closes at once the time to do it, and its reset the time to come back.
    thread::sleep(Duration::from_millis(50));
    late.send(b"GET /hello HTTP/1.1\r\nHost: t\r\n\r\n");
    thread::sleep(Duration::from_millis(50));
    let mut raw = Vec::new();
    let clean = late.s.read_to_end(&mut raw).is_ok();
    check(
        "a request sent after the refusal does not turn the 503 into a reset",
        clean && raw.starts_with(b"HTTP/1.1 503"),
    );
    drop(late);
    ctl2.gate.open();
    for b in busy.iter_mut() {
        assert_eq!(b.read_response(false).unwrap().text(), "released");
    }
    busy.clear(); // a worker is pinned to its keep-alive connection until the client leaves: this is what frees the queue
    for q in queued.iter_mut() {
        assert_eq!(q.read_response(false).unwrap().text(), "echo:queued");
    }
    check(
        "admitted work (in workers and in the queue) all completed",
        true,
    );
    let mut again = Client::connect(srv.addr);
    check(
        "after the burst the server accepts again",
        again.get("/hello").status == 200,
    );
    drop((busy, queued, shed, again));
    srv.shutdown();
}

pub fn handler_panic(fx: &Fixture) {
    let (public, ctl) = (fx.public.as_path(), &fx.ctl);
    // ---- 10. panic isolation with a single worker
    println!("\n[10] panic in a handler (1 worker)");
    let mut cfg = test_cfg();
    cfg.workers = 1;
    let srv = Server::start(cfg, build_app(public, ctl.clone())).unwrap();
    let mut c = Client::connect(srv.addr);
    let r = c.get("/panic");
    println!("  GET /panic -> {} {:?}", r.status, r.text().trim());
    check("panicking handler returns 500", r.status == 500);
    check(
        "same connection keeps working",
        c.get("/hello").text() == "hello",
    );
    drop(c);
    let mut c2 = Client::connect(srv.addr); // can only be served by the one and only worker
    check(
        "the single worker survived and serves a new connection",
        c2.get("/echo/alive").text() == "echo:alive",
    );
    check(
        "panic counted, no worker-level panic",
        srv.metrics().handler_panics.load(SeqCst) == 1
            && srv.metrics().worker_panics.load(SeqCst) == 0,
    );
    drop(c2);
    srv.shutdown();
}
