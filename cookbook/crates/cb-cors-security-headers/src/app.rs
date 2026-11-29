//! The inner API both CORS servers wrap: `GET /api/data`, and a `POST`/`PUT` that counts its writes, so a check can
//! see a request that ran although the browser hid the answer. The clock and the rate window serve the hardened server.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use serde_json::json;

pub(crate) const APP_ORIGIN: &str = "https://app.example.com";
pub(crate) const ADMIN_ORIGIN: &str = "https://admin.example.com";
pub(crate) const EVIL: &str = "https://evil.example";
pub(crate) const T0: u64 = 1_700_000_000;

pub(crate) struct App {
    pub(crate) writes: AtomicU32,
    pub(crate) now: Arc<AtomicU64>,
    pub(crate) window: Mutex<(u64, u32)>, // (window start, requests in window)
}

pub(crate) type St = State<Arc<App>>;

async fn data_get() -> impl IntoResponse {
    (
        [("x-request-id", "req-1")],
        Json(json!({ "items": [1, 2, 3] })),
    )
}

async fn data_write(State(app): St, body: String) -> impl IntoResponse {
    app.writes.fetch_add(1, Ordering::SeqCst);
    (StatusCode::CREATED, format!("stored {} bytes", body.len()))
}

pub(crate) fn api(app: Arc<App>) -> Router {
    Router::new()
        .route("/api/data", get(data_get).post(data_write).put(data_write))
        .with_state(app)
}

pub(crate) fn new_app() -> Arc<App> {
    Arc::new(App {
        writes: AtomicU32::new(0),
        now: Arc::new(AtomicU64::new(T0)),
        window: Mutex::new((T0, 0)),
    })
}
