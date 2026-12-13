//! The three backends (`b1.test` to `b3.test`). Each one echoes what it RECEIVED (method, URI, headers, body size),
//! which is leg 2 of the transcript, and sets hop-by-hop headers of its own that the proxy must strip. A [`Ctl`] per
//! backend lets the checks make it slow, failing or down, and counts its hits and requests in flight.

use axum::{Router, body::Body, extract::State, http::Request, response::Response, routing::get};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

use crate::transcript::Srv;

pub(crate) struct Ctl {
    name: String,
    pub(crate) up: AtomicBool,
    pub(crate) delay_ms: AtomicU64,
    pub(crate) fail500: AtomicBool,
    pub(crate) fail503: AtomicBool,
    pub(crate) hits: AtomicU32,
    pub(crate) inflight: AtomicU32,
}
impl Ctl {
    fn new(n: &str) -> Arc<Ctl> {
        Arc::new(Ctl {
            name: n.into(),
            up: AtomicBool::new(true),
            delay_ms: AtomicU64::new(0),
            fail500: AtomicBool::new(false),
            fail503: AtomicBool::new(false),
            hits: AtomicU32::new(0),
            inflight: AtomicU32::new(0),
        })
    }
}

fn json_resp(status: u16, hs: &[(&str, String)], v: Value) -> Response {
    let mut b = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in hs {
        b = b.header(*k, v);
    }
    b.body(Body::from(v.to_string())).unwrap()
}
pub(crate) async fn healthz(State(c): State<Arc<Ctl>>) -> Response {
    json_resp(
        if c.up.load(SeqCst) { 200 } else { 503 },
        &[],
        json!({"backend": c.name}),
    )
}
/// Echo what the backend RECEIVED: this is "leg 2" of the transcript.
pub(crate) async fn echo(State(c): State<Arc<Ctl>>, req: Request<Body>) -> Response {
    c.hits.fetch_add(1, SeqCst);
    c.inflight.fetch_add(1, SeqCst);
    let d = c.delay_ms.load(SeqCst);
    if d > 0 {
        tokio::time::sleep(Duration::from_millis(d)).await;
    }
    let (parts, body) = req.into_parts();
    let mut n = 0usize;
    let mut s = body.into_data_stream();
    while let Some(ch) = s.next().await {
        n += ch.map(|b| b.len()).unwrap_or(0);
    }
    c.inflight.fetch_sub(1, SeqCst);
    let mut hs = serde_json::Map::new();
    for (k, v) in &parts.headers {
        hs.insert(k.as_str().to_string(), json!(v.to_str().unwrap_or("?")));
    }
    let st = if c.fail503.load(SeqCst) {
        503
    } else if c.fail500.load(SeqCst) {
        500
    } else {
        200
    };
    // keep-alive/connection-style headers set by the backend: the proxy must not forward them
    json_resp(
        st,
        &[
            ("x-backend", c.name.clone()),
            ("keep-alive", "timeout=5".into()),
            ("proxy-authenticate", "Basic realm=internal".into()),
            ("x-app", "v1".into()),
        ],
        json!({"backend": c.name, "method": parts.method.as_str(), "uri": parts.uri.to_string(), "headers": hs, "body_bytes": n}),
    )
}
async fn stream_route(State(c): State<Arc<Ctl>>) -> Response {
    c.hits.fetch_add(1, SeqCst);
    let s = futures_util::stream::iter(0..5).then(|i| async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok::<_, std::io::Error>(format!("chunk{i};"))
    });
    Response::builder()
        .status(200)
        .body(Body::from_stream(s))
        .unwrap()
}
pub(crate) async fn start_backend(name: &str) -> (Srv, Arc<Ctl>) {
    let ctl = Ctl::new(name);
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/stream", get(stream_route))
        .fallback(echo)
        .with_state(ctl.clone());
    (Srv::start_named(&format!("{name}.test"), app).await, ctl)
}
