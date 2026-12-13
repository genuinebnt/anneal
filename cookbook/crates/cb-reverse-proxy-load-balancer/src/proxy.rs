//! The proxy itself. It strips hop-by-hop headers in both directions, OVERWRITES `X-Forwarded-*` and `Forwarded`
//! (or extends them for a trusted peer), accepts or replaces `X-Request-Id`, buffers small bodies so it can retry them
//! and streams large ones, and maps failures: a timeout to 504, an unreachable upstream to 502, nothing healthy to 503
//! with `Retry-After`. Only idempotent requests are retried, except after a connect error, when nothing was sent.

use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderName, HeaderValue, Request},
    response::Response,
};
use futures_util::StreamExt;
use reqwest::Client;
use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot};

use crate::strategy::Strategy;
use crate::transcript::{NAMES, Srv};
use crate::upstream::{B, Fwd, Guard, Px, is_idempotent, plain, strip_hop, valid_rid};

pub(crate) async fn proxy(
    State(px): State<Arc<Px>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request<Body>,
) -> Response {
    let (parts, body) = req.into_parts();
    let method = parts.method.as_str().to_string();
    let pq = parts
        .uri
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/")
        .to_string();
    let rid = match parts
        .headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
    {
        Some(v) if valid_rid(v) => v.to_string(),
        _ => format!("req-{:04}", px.rid.fetch_add(1, SeqCst) + 1), // missing or malformed (log injection!) => ours
    };
    // ---- request headers: drop hop-by-hop and everything the client may have forged
    let mut h = strip_hop(&parts.headers);
    let orig_host = h
        .remove("host")
        .and_then(|v| v.to_str().ok().map(str::to_string))
        .unwrap_or_default();
    let (old_xff, old_proto) = (h.remove("x-forwarded-for"), h.remove("x-forwarded-proto"));
    for n in ["x-forwarded-host", "forwarded", "x-request-id", "via"] {
        h.remove(n);
    }
    let (xff, proto) = match &*px.fwd.lock().unwrap() {
        Fwd::Overwrite => (peer.ip().to_string(), "http".to_string()),
        Fwd::TrustedProxies(t) if t.contains(&peer.ip()) => (
            match old_xff.and_then(|v| v.to_str().ok().map(str::to_string)) {
                Some(o) => format!("{o}, {}", peer.ip()),
                None => peer.ip().to_string(),
            },
            old_proto
                .and_then(|v| v.to_str().ok().map(str::to_string))
                .filter(|p| p == "https" || p == "http")
                .unwrap_or("http".into()),
        ),
        Fwd::TrustedProxies(_) => (peer.ip().to_string(), "http".to_string()),
    };
    let ins = |h: &mut HeaderMap, k: &'static str, v: &str| {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(HeaderName::from_static(k), v);
        }
    };
    ins(&mut h, "x-forwarded-for", &xff);
    ins(&mut h, "x-forwarded-proto", &proto);
    ins(&mut h, "x-forwarded-host", &orig_host);
    ins(
        &mut h,
        "forwarded",
        &format!("for={};proto={};host=\"{}\"", peer.ip(), proto, orig_host),
    );
    ins(&mut h, "x-request-id", &rid);
    ins(&mut h, "via", "1.1 forge-proxy");
    // ---- body: small + length known => buffer (so it can be replayed on retry); otherwise stream, single attempt
    let cl = parts
        .headers
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());
    let no_body = cl.is_none() && !parts.headers.contains_key("transfer-encoding");
    let (buffered, mut streaming) = if no_body {
        (Some(bytes::Bytes::new()), None)
    } else if cl.is_some_and(|n| n <= 64 * 1024) {
        match axum::body::to_bytes(body, 64 * 1024).await {
            Ok(b) => (Some(b), None),
            Err(_) => return plain(400, "bad body", &[]),
        }
    } else {
        (None, Some(body))
    };
    let sticky = parts
        .headers
        .get("x-user-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or(peer.ip().to_string());
    let (mut excluded, mut tries) = (vec![], 0);
    let mut last: Option<(u16, &str)> = None;
    loop {
        let strat = px.strat.lock().unwrap().clone();
        let Some(i) = strat.pick(&sticky, &px.views(&excluded)) else {
            return match last {
                Some((s, m)) => plain(s, m, &[("x-request-id", rid)]),
                None => plain(
                    503,
                    "no healthy upstream",
                    &[("retry-after", "5".into()), ("x-request-id", rid)],
                ),
            };
        };
        tries += 1;
        let b = px.bs[i].clone();
        b.tries.fetch_add(1, SeqCst);
        let guard = Guard(b.clone());
        b.active.fetch_add(1, SeqCst);
        let mut rb =
            px.c.request(parts.method.clone(), format!("{}{pq}", b.base))
                .headers(h.clone())
                .timeout(Duration::from_millis(px.timeout_ms.load(SeqCst)));
        rb = match (&buffered, streaming.take()) {
            (Some(bytes), _) => rb.body(bytes.clone()),
            (None, Some(s)) => rb.body(reqwest::Body::wrap_stream(s.into_data_stream())),
            (None, None) => unreachable!(),
        };
        let replayable = buffered.is_some();
        match rb.send().await {
            Ok(resp) => {
                let st = resp.status().as_u16();
                if matches!(st, 502..=504) {
                    // bad gateway, unavailable, gateway timeout
                    px.record(i, false);
                    if replayable && is_idempotent(&method) && tries < 3 {
                        excluded.push(i);
                        last = Some((st, "upstream unavailable"));
                        continue;
                    }
                } else {
                    px.record(i, true);
                }
                let mut out = Response::builder().status(st);
                for (k, v) in strip_hop(resp.headers()).iter() {
                    out = out.header(k, v);
                }
                let stream = resp.bytes_stream().map(move |c| {
                    let _g = &guard;
                    c.map_err(std::io::Error::other)
                }); // guard lives as long as the body
                return out
                    .header("via", "1.1 forge-proxy")
                    .header("x-request-id", &rid)
                    .header("x-served-by", &b.name)
                    .body(Body::from_stream(stream))
                    .unwrap();
            }
            Err(e) => {
                px.record(i, false);
                let (status, msg) = if e.is_timeout() {
                    (504, "upstream timed out")
                } else {
                    (502, "upstream unreachable")
                };
                // connect errors mean NOTHING was sent: safe to retry any method. Timeouts/resets: only idempotent ones.
                if replayable && tries < 3 && (e.is_connect() || is_idempotent(&method)) {
                    excluded.push(i);
                    last = Some((status, msg));
                    continue;
                }
                return plain(status, msg, &[("x-request-id", rid)]);
            }
        }
    }
}

pub(crate) async fn start_proxy(px: Arc<Px>) -> Srv {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let app = Router::new()
        .fallback(proxy)
        .with_state(px)
        .into_make_service_with_connect_info::<SocketAddr>();
    let h = tokio::spawn(async move {
        axum::serve(l, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    NAMES
        .lock()
        .unwrap()
        .push((addr.to_string(), "proxy.test".into()));
    Srv {
        addr,
        tx: Some(tx),
        h,
    }
}
pub(crate) fn new_px(
    c: &Client,
    backends: &[(&str, String, u32)],
    strat: Arc<dyn Strategy>,
    clock: Arc<AtomicU64>,
) -> Arc<Px> {
    let bs = backends
        .iter()
        .map(|(n, base, w)| {
            Arc::new(B {
                name: n.to_string(),
                base: base.clone(),
                weight: *w,
                active: AtomicU32::new(0),
                healthy: AtomicBool::new(true),
                fails: AtomicU32::new(0),
                ejected_until: AtomicU64::new(0),
                ok_streak: AtomicU32::new(0),
                bad_streak: AtomicU32::new(0),
                tries: AtomicU32::new(0),
            })
        })
        .collect();
    Arc::new(Px {
        c: c.clone(),
        bs,
        strat: Mutex::new(strat),
        clock,
        fwd: Mutex::new(Fwd::Overwrite),
        timeout_ms: AtomicU64::new(2000),
        rid: AtomicU32::new(0),
        eject_ms: 30_000,
    })
}
