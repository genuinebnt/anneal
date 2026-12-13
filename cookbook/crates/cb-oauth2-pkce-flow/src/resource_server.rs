//! The resource server (`rs.test`): the notes API. It checks every bearer token by introspection (RFC 7662) and
//! enforces scopes: 401 with `WWW-Authenticate: Bearer` when the token is missing or dead, 403 `insufficient_scope`
//! when it is alive but too weak.

use axum::{body::Bytes, extract::State, http::HeaderMap, response::Response};
use reqwest::Client;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering::SeqCst},
};

use crate::protocol::json_resp;

pub(crate) struct Rs {
    pub(crate) c: Client,
    pub(crate) as_url: String,
    pub(crate) notes: Mutex<Vec<String>>,
    pub(crate) introspections: AtomicU64,
}

fn www_auth(extra: &str) -> [(&'static str, String); 2] {
    [
        ("www-authenticate", format!("Bearer realm=\"notes\"{extra}")),
        ("cache-control", "no-store".into()),
    ]
}
// The error is the finished reply, handed straight back by the handler: boxing it would buy nothing.
#[allow(clippy::result_large_err)]
async fn rs_guard(rs: &Rs, headers: &HeaderMap, need: &str) -> Result<Value, Response> {
    let Some(tok) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    else {
        return Err(json_resp(
            401,
            &[("www-authenticate", "Bearer realm=\"notes\"".into())],
            json!({"error": "missing bearer token"}),
        ));
    };
    rs.introspections.fetch_add(1, SeqCst);
    let info: Value =
        rs.c.post(format!("{}/introspect", rs.as_url))
            .header("x-rs-secret", "rs-secret")
            .form(&[("token", tok)])
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
    if info["active"] != true {
        return Err(json_resp(
            401,
            &www_auth(", error=\"invalid_token\", error_description=\"token expired or revoked\""),
            json!({"error": "invalid_token"}),
        ));
    }
    if !info["scope"]
        .as_str()
        .unwrap_or("")
        .split(' ')
        .any(|s| s == need)
    {
        return Err(json_resp(
            403,
            &www_auth(&format!(", error=\"insufficient_scope\", scope=\"{need}\"")),
            json!({"error": "insufficient_scope", "required": need}),
        ));
    }
    Ok(info)
}
pub(crate) async fn notes_get(State(rs): State<Arc<Rs>>, headers: HeaderMap) -> Response {
    match rs_guard(&rs, &headers, "notes:read").await {
        Ok(i) => json_resp(
            200,
            &[],
            json!({"user": i["sub"], "notes": *rs.notes.lock().unwrap()}),
        ),
        Err(r) => r,
    }
}
pub(crate) async fn notes_post(
    State(rs): State<Arc<Rs>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match rs_guard(&rs, &headers, "notes:write").await {
        Ok(_) => {
            rs.notes
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&body).to_string());
            json_resp(201, &[], json!({"created": true}))
        }
        Err(r) => r,
    }
}
