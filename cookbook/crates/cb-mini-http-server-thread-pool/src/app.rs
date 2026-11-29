//! The demo application: its routes, its middleware (request id, logging, timing, catching panics) and the test
//! controls (`Gate`, `Ctl`) that let the checks hold a handler where they want it.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};
use std::{fs, thread};

use crate::metrics::Metrics;
use crate::response::Response;
use crate::router::{App, Middleware, Router};
use crate::static_files::serve_static;

/// A gate that handlers can block on (used to saturate the pool deterministically in tests).
pub(crate) struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
    pub(crate) entered: AtomicUsize,
}

impl Gate {
    fn new() -> Gate {
        Gate {
            open: Mutex::new(false),
            cv: Condvar::new(),
            entered: AtomicUsize::new(0),
        }
    }
    fn wait(&self) {
        self.entered.fetch_add(1, SeqCst);
        let g = self.open.lock().unwrap();
        let _ = self
            .cv
            .wait_timeout_while(g, Duration::from_secs(10), |o| !*o)
            .unwrap(); // never blocks forever
    }
    pub(crate) fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// The test controls of one app: the gate `/block` waits on, the sender `/slow` reports its start on, the request
/// log, and the next request id.
pub(crate) struct Ctl {
    pub(crate) gate: Gate,
    slow_started: Mutex<mpsc::Sender<()>>,
    pub(crate) log: Mutex<VecDeque<String>>,
    next_id: AtomicU64,
}

impl Ctl {
    pub(crate) fn new(slow_started: mpsc::Sender<()>) -> Ctl {
        Ctl {
            gate: Gate::new(),
            slow_started: Mutex::new(slow_started),
            log: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(1),
        }
    }
}

pub(crate) fn build_app(site: &Path, ctl: Arc<Ctl>) -> App {
    let metrics = Arc::new(Metrics::new());
    let mut r = Router::default();
    r.add("GET", "/", |_, _| {
        Response::text(
            200,
            "mini-http: try /hello /echo/:word /static/index.txt /metrics\n",
        )
    });
    r.add("GET", "/hello", |_, _| Response::text(200, "hello"));
    r.add("GET", "/echo/:word", |_, p| {
        Response::text(200, format!("echo:{}", p.get("word")))
    });
    r.add("GET", "/users/:id/posts/:post", |_, p| {
        Response::text(200, format!("user={} post={}", p.get("id"), p.get("post")))
    });
    r.add("POST", "/echo-body", |req, _| {
        Response::new(200)
            .header("Content-Type", "application/octet-stream")
            .header("X-Body-Len", req.body.len().to_string())
            .bytes(req.body.clone())
    });
    r.add("POST", "/upload", |req, _| {
        Response::text(200, format!("received {} bytes", req.body.len()))
    });
    r.add("GET", "/stream/:n", |_, p| {
        let n: usize = p.get("n").parse().unwrap_or(0).min(1000);
        Response::new(200)
            .header("Content-Type", "text/plain")
            .body_stream((0..n).map(|i| format!("line {i}\n").into_bytes()))
    });
    let root = fs::canonicalize(site).expect("site dir");
    r.add("GET", "/static/*path", move |req, p| {
        serve_static(&root, p.get("path"), req)
    });
    let m = metrics.clone();
    r.add("GET", "/metrics", move |_, _| {
        Response::new(200)
            .header("Content-Type", "text/plain; version=0.0.4")
            .bytes(m.render().into_bytes())
    });
    r.add("GET", "/panic", |_, _| panic!("handler bug (intentional)"));
    let c = ctl.clone();
    r.add("GET", "/block", move |_, _| {
        c.gate.wait();
        Response::text(200, "released")
    });
    let c = ctl.clone();
    r.add("GET", "/slow", move |_, _| {
        let _ = c.slow_started.lock().unwrap().send(());
        thread::sleep(Duration::from_millis(150));
        Response::text(200, "slow done")
    });

    let c = ctl.clone();
    let request_id: Middleware = Arc::new(move |req, next| {
        let id = match req.header("x-request-id") {
            Some(v)
                if !v.is_empty()
                    && v.len() <= 64
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
            {
                v.to_string()
            }
            _ => format!("req-{:06}", c.next_id.fetch_add(1, SeqCst)),
        };
        next(req).header("X-Request-Id", id)
    });
    let c = ctl.clone();
    let logging: Middleware = Arc::new(move |req, next| {
        let t = Instant::now();
        let resp = next(req);
        let mut log = c.log.lock().unwrap();
        if log.len() == 64 {
            log.pop_front();
        }
        log.push_back(format!(
            "{} {} -> {} ({} us)",
            req.method,
            req.path,
            resp.status,
            t.elapsed().as_micros()
        ));
        resp
    });
    let m = metrics.clone();
    let timing: Middleware = Arc::new(move |req, next| {
        let t = Instant::now();
        let resp = next(req);
        let us = t.elapsed().as_micros() as u64;
        m.latency.record(us);
        resp.header(
            "Server-Timing",
            format!("app;dur={:.3}", us as f64 / 1000.0),
        )
    });
    let m = metrics.clone();
    let catch_panic: Middleware =
        Arc::new(
            move |req, next| match catch_unwind(AssertUnwindSafe(|| next(req))) {
                Ok(r) => r,
                Err(_) => {
                    m.handler_panics.fetch_add(1, SeqCst);
                    Response::text(500, "500 Internal Server Error\n")
                }
            },
        );
    App {
        router: r,
        mws: vec![request_id, logging, timing, catch_panic],
        metrics,
    }
}
