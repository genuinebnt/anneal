//! The client app (`app.test`), as a backend for frontend: the tokens stay on the server and the browser only holds a
//! session cookie. `/start` makes the PKCE verifier and the `state`, `/callback` checks `state` against the session
//! and exchanges the code, and `/notes` calls the API, refreshing once when the access token is rejected.

use axum::{
    body::{Body, Bytes},
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use reqwest::Client;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

use crate::crypto::ct_eq;
use crate::protocol::{CLIENT_ID, json_resp, pct, pkce_challenge, rand_b64, redirect};
use crate::transcript::call;

#[derive(Default, Clone)]
pub(crate) struct Sess {
    state: String,
    verifier: String,
    redirect_uri: String,
    pub(crate) tokens: Option<Value>,
}
pub(crate) struct Ca {
    pub(crate) c: Client,
    pub(crate) as_url: String,
    pub(crate) rs_url: String,
    pub(crate) me: RwLock<String>,
    pub(crate) sessions: Mutex<HashMap<String, Sess>>,
    pub(crate) rng: Mutex<u64>,
    pub(crate) n: AtomicU64,
}
fn cookie_sid(h: &HeaderMap) -> Option<String> {
    h.get("cookie").and_then(|v| v.to_str().ok()).and_then(|c| {
        c.split(';')
            .find_map(|p| p.trim().strip_prefix("sid=").map(str::to_string))
    })
}

pub(crate) async fn ca_start(
    State(ca): State<Arc<Ca>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let (verifier, state) = {
        let mut r = ca.rng.lock().unwrap();
        (rand_b64(&mut r, 32), rand_b64(&mut r, 16))
    };
    let sid = format!("sid{}", ca.n.fetch_add(1, SeqCst) + 1);
    let me = ca.me.read().unwrap().clone();
    let redirect_uri = q
        .get("redirect_uri")
        .cloned()
        .unwrap_or(format!("{me}/callback"));
    let scope = q.get("scope").cloned().unwrap_or("notes:read".into());
    ca.sessions.lock().unwrap().insert(
        sid.clone(),
        Sess {
            state: state.clone(),
            verifier: verifier.clone(),
            redirect_uri: redirect_uri.clone(),
            tokens: None,
        },
    );
    let url = format!(
        "{}/authorize?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        ca.as_url,
        pct(&redirect_uri),
        pct(&scope),
        pct(&state),
        pct(&pkce_challenge(&verifier))
    );
    redirect(
        &url,
        &[(
            "set-cookie",
            format!("sid={sid}; HttpOnly; SameSite=Lax; Path=/"),
        )],
    )
}

pub(crate) async fn ca_callback(
    State(ca): State<Arc<Ca>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(sid) = cookie_sid(&headers) else {
        return json_resp(400, &[], json!({"error": "no session cookie"}));
    };
    let Some(sess) = ca.sessions.lock().unwrap().get(&sid).cloned() else {
        return json_resp(400, &[], json!({"error": "unknown session"}));
    };
    let got = q.get("state").cloned().unwrap_or_default();
    if !ct_eq(got.as_bytes(), sess.state.as_bytes()) {
        return json_resp(
            400,
            &[],
            json!({"error": "state mismatch: possible CSRF, authorization response rejected"}),
        );
    }
    if let Some(e) = q.get("error") {
        return json_resp(
            403,
            &[],
            json!({"error": e, "description": q.get("error_description")}),
        );
    }
    let Some(code) = q.get("code") else {
        return json_resp(400, &[], json!({"error": "no code"}));
    };
    let r = call(&ca.c, ca.c.post(format!("{}/token", ca.as_url)).form(&[("grant_type", "authorization_code"), ("code", code.as_str()), ("redirect_uri", sess.redirect_uri.as_str()), ("client_id", CLIENT_ID), ("code_verifier", sess.verifier.as_str())]),
        "   app -> as: back-channel token exchange (PKCE verifier sent here, never through the browser)").await;
    if r.status != 200 {
        return json_resp(
            502,
            &[],
            json!({"error": "token exchange failed", "as_said": r.json()}),
        );
    }
    let t = r.json();
    let scope = t["scope"].clone();
    let mut m = ca.sessions.lock().unwrap();
    let s = m.get_mut(&sid).unwrap();
    s.tokens = Some(t);
    s.verifier.clear(); // one use
    json_resp(
        200,
        &[],
        json!({"logged_in": true, "user": "alice", "scope": scope}),
    )
}

async fn ca_api(ca: &Ca, headers: &HeaderMap, method: &str, body: String) -> Response {
    let Some(sid) = cookie_sid(headers) else {
        return json_resp(401, &[], json!({"error": "not logged in"}));
    };
    for attempt in 0..2 {
        let Some(tokens) = ca
            .sessions
            .lock()
            .unwrap()
            .get(&sid)
            .and_then(|s| s.tokens.clone())
        else {
            return json_resp(401, &[], json!({"error": "not logged in"}));
        };
        let url = format!("{}/api/notes", ca.rs_url);
        let rb = if method == "GET" {
            ca.c.get(url)
        } else {
            ca.c.post(url).body(body.clone())
        };
        let r = call(
            &ca.c,
            rb.bearer_auth(tokens["access_token"].as_str().unwrap()),
            &format!("   app -> rs: {method} /api/notes with the access token"),
        )
        .await;
        if r.status == 401 && attempt == 0 && r.h("www-authenticate").contains("invalid_token") {
            let rt = tokens["refresh_token"].as_str().unwrap().to_string();
            let rr = call(
                &ca.c,
                ca.c.post(format!("{}/token", ca.as_url)).form(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", rt.as_str()),
                    ("client_id", CLIENT_ID),
                ]),
                "   app -> as: access token rejected, refreshing (rotation)",
            )
            .await;
            if rr.status != 200 {
                if let Some(s) = ca.sessions.lock().unwrap().get_mut(&sid) {
                    s.tokens = None;
                }
                return json_resp(
                    401,
                    &[],
                    json!({"error": "reauthentication_required", "as_said": rr.json()["error"]}),
                );
            }
            ca.sessions.lock().unwrap().get_mut(&sid).unwrap().tokens = Some(rr.json());
            continue;
        }
        let mut b = Response::builder()
            .status(r.status)
            .header("content-type", "application/json");
        if !r.h("www-authenticate").is_empty() {
            b = b.header("www-authenticate", r.h("www-authenticate"));
        }
        return b.body(Body::from(r.body)).unwrap();
    }
    json_resp(502, &[], json!({"error": "unreachable"}))
}
pub(crate) async fn ca_notes_get(State(ca): State<Arc<Ca>>, headers: HeaderMap) -> Response {
    ca_api(&ca, &headers, "GET", String::new()).await
}
pub(crate) async fn ca_notes_post(
    State(ca): State<Arc<Ca>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    ca_api(
        &ca,
        &headers,
        "POST",
        String::from_utf8_lossy(&body).to_string(),
    )
    .await
}
