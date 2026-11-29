//! A small client for the checks: it sends a request through `tower::ServiceExt::oneshot` (no sockets) and prints a
//! one-line transcript of the reply. Also helpers that wait for a job to reach a status.

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::app::App;

pub(crate) struct Reply {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
}

impl Reply {
    pub(crate) fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON body")
    }
    pub(crate) fn error_code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .expect("error code")
            .to_string()
    }
}

pub(crate) async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut b = axum::http::Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    if !body.is_empty() {
        b = b.header("content-type", "application/json");
    }
    let resp = app
        .clone()
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let (status, headers) = (resp.status(), resp.headers().clone());
    let body = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let shown: String = body.replace('\n', " | ").chars().take(110).collect();
    println!("  {method:<4} {uri:<24} -> {status} {shown}");
    Reply {
        status,
        headers,
        body,
    }
}

pub(crate) fn spec_json(source: &str, work_ms: u64) -> String {
    json!({"source": source, "width": 640, "height": 480, "format": "webp", "work_ms": work_ms})
        .to_string()
}

pub(crate) async fn create(app: &Router, key: &str, body: &str) -> Reply {
    call(app, "POST", "/v1/jobs", &[("idempotency-key", key)], body).await
}

/// Poll until the job reaches `want` (generous 10 s margin; normally takes milliseconds).
pub(crate) async fn wait_status(app: &Router, id: u64, want: &str) -> Value {
    for _ in 0..1000 {
        let resp = app
            .clone()
            .oneshot(get_req(&format!("/v1/jobs/{id}")))
            .await
            .unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        if v["status"] == want {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("job {id} never reached {want}");
}

fn get_req(uri: &str) -> axum::http::Request<Body> {
    axum::http::Request::builder()
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

pub(crate) async fn wait_all_terminal(app: &App) {
    for _ in 0..1000 {
        if app.store().jobs.values().all(|j| j.status.is_terminal()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("jobs never finished");
}
