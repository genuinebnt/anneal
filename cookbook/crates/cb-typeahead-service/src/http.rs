//! The HTTP layer (axum): `GET /suggest`, `POST /events`, `POST /index`, `GET /metrics`, the request limits, and a
//! server on a loopback port that stops cleanly.

use crate::MAX_BATCH;
use crate::MAX_TEXT_CHARS;
use crate::engine::Engine;
use crate::terms::Op;
use crate::terms::score_at;
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

#[derive(Deserialize)]
struct SuggestParams {
    q: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct EventBody {
    term: String,
}

#[derive(Deserialize)]
struct TermIn {
    term: String,
    #[serde(default = "one")]
    count: u32,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
struct IndexBody {
    terms: Vec<TermIn>,
}

type Shared = Arc<Engine>;

fn too_long(s: &str) -> bool {
    s.chars().nth(MAX_TEXT_CHARS).is_some()
}

fn refuse(why: &str) -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"ok": false, "error": why})),
    )
}

async fn h_suggest(
    State(e): State<Shared>,
    Query(p): Query<SuggestParams>,
) -> (StatusCode, Json<Value>) {
    if p.q.as_deref().is_some_and(too_long) {
        return refuse("q is too long");
    }
    let t = Instant::now();
    let ans = e.suggest(p.q.as_deref().unwrap_or(""), p.limit.unwrap_or(5));
    e.stats.latency.record(t.elapsed().as_micros() as u64);
    let now = e.clock.now();
    let items: Vec<Value> = ans
        .hits
        .iter()
        .map(|h| json!({"term": h.term, "score": (score_at(h.weight, now) * 1000.0).round() / 1000.0, "kind": h.kind.name(), "dist": h.dist}))
        .collect();
    (
        StatusCode::OK,
        Json(
            json!({"q": p.q.unwrap_or_default(), "normalized": ans.norm, "epoch": ans.epoch, "cached": ans.cached, "suggestions": items}),
        ),
    )
}

async fn h_events(State(e): State<Shared>, Json(b): Json<EventBody>) -> (StatusCode, Json<Value>) {
    if too_long(&b.term) {
        return refuse("term is too long");
    }
    let a = e.apply(Op::Event(b.term.clone()));
    if a.changed {
        (
            StatusCode::OK,
            Json(json!({"ok": true, "epoch": e.epoch()})),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": format!("unknown term {:?}", b.term)})),
        )
    }
}

async fn h_index(State(e): State<Shared>, Json(b): Json<IndexBody>) -> (StatusCode, Json<Value>) {
    if b.terms.len() > MAX_BATCH || b.terms.iter().any(|t| too_long(&t.term)) {
        return refuse("too many terms, or a term is too long");
    }
    let a = e.apply(Op::Add(
        b.terms.into_iter().map(|t| (t.term, t.count)).collect(),
    ));
    (
        StatusCode::OK,
        Json(json!({"added": a.added, "existing": a.existing, "epoch": e.epoch()})),
    )
}

async fn h_metrics(State(e): State<Shared>) -> String {
    e.metrics_text()
}

/// The four routes: `GET /suggest?q=&limit=`, `POST /events`, `POST /index` and `GET /metrics`.
pub fn router(e: Shared) -> Router {
    Router::new()
        .route("/suggest", get(h_suggest))
        .route("/events", post(h_events))
        .route("/index", post(h_index))
        .route("/metrics", get(h_metrics))
        .with_state(e)
}

/// A running server: its address, and a handle to stop it.
pub struct Http {
    pub addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

/// Serves the engine on a free loopback port (`127.0.0.1:0`).
pub async fn serve(e: Shared) -> Http {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(l, router(e))
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });
    Http {
        addr,
        stop: Some(tx),
        task,
    }
}

impl Http {
    /// Shuts the server down gracefully, waiting at most three seconds.
    pub async fn stop(mut self) {
        let _ = self.stop.take().map(|t| t.send(()));
        let _ = tokio::time::timeout(Duration::from_secs(3), self.task).await; // never hangs on lingering keep-alive connections
    }
}

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}
