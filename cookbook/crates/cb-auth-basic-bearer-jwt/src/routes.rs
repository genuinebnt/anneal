//! The routes, one per scheme: HTTP Basic, an API key (401 against 403), an opaque bearer token, two JWT routes, and
//! the token and refresh endpoints. Refresh tokens are single use and rotate; reusing a consumed one revokes its whole
//! family. The access log middleware records whether credentials were present, never their value.

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;

use crate::crypto::{b64_std_decode, ct_eq, hex, random_bytes, sha256};
use crate::service::{App, Claims, St, auth_header, challenge, pw_hash};

async fn basic(State(app): St, h: axum::http::HeaderMap) -> Response {
    let creds = auth_header(&h)
        .filter(|(s, _)| s == "basic")
        .and_then(|(_, c)| b64_std_decode(&c))
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| {
            s.split_once(':')
                .map(|(u, p)| (u.to_string(), p.to_string()))
        }); // first colon splits; password may contain ':'
    let Some((user, pw)) = creds else {
        return challenge("Basic", "realm=\"cookbook\", charset=\"UTF-8\"");
    };
    // Always hash, even for unknown users, so response time does not reveal which usernames exist.
    let (salt, want) = app
        .users
        .get(user.as_str())
        .map(|(s, w)| (*s, w.as_str()))
        .unwrap_or(("x", "00"));
    if ct_eq(pw_hash(salt, &pw).as_bytes(), want.as_bytes()) {
        format!("hello {user}").into_response()
    } else {
        challenge("Basic", "realm=\"cookbook\", charset=\"UTF-8\"")
    }
}

async fn api_key(State(app): St, h: axum::http::HeaderMap, method: axum::http::Method) -> Response {
    let Some(k) = h.get("x-api-key").and_then(|v| v.to_str().ok()) else {
        return challenge("ApiKey", "header=\"X-API-Key\"");
    };
    let Some((owner, scopes)) = app.api_keys.get(&hex(&sha256(k.as_bytes()))) else {
        return challenge("ApiKey", "header=\"X-API-Key\"");
    };
    let need = if method == axum::http::Method::GET {
        "read"
    } else {
        "write"
    };
    if !scopes.contains(&need) {
        return (
            StatusCode::FORBIDDEN,
            format!("key of {owner} lacks scope {need}"),
        )
            .into_response(); // known caller, not allowed
    }
    format!("{owner} may {need}").into_response()
}

async fn opaque(State(app): St, h: axum::http::HeaderMap) -> Response {
    match auth_header(&h).filter(|(s, _)| s == "bearer") {
        None => challenge("Bearer", "realm=\"pat\""),
        Some((_, t)) => match app.opaque.get(&hex(&sha256(t.as_bytes()))) {
            Some(u) => format!("token belongs to {u}").into_response(),
            None => challenge("Bearer", "realm=\"pat\", error=\"invalid_token\""),
        },
    }
}

async fn jwt_me(Claims(c): Claims) -> Json<Value> {
    Json(json!({ "sub": c["sub"], "scope": c["scope"] }))
}

async fn jwt_admin(Claims(c): Claims) -> Response {
    if c["scope"]
        .as_str()
        .is_some_and(|s| s.split(' ').any(|x| x == "admin"))
    {
        "welcome, admin".into_response()
    } else {
        (
            StatusCode::FORBIDDEN,
            [(
                header::WWW_AUTHENTICATE,
                "Bearer error=\"insufficient_scope\", scope=\"admin\"",
            )],
            "forbidden",
        )
            .into_response()
    }
}

fn new_refresh(app: &App, user: &str, family: u32) -> String {
    let rt = hex(&random_bytes(24));
    app.refresh.lock().unwrap().insert(
        hex(&sha256(rt.as_bytes())),
        (user.to_string(), family, false),
    );
    rt
}

fn token_response(app: &App, user: &str, scope: &str, family: u32) -> Response {
    let body = json!({ "access_token": app.issue(user, scope, "cookbook-api", 900), "token_type": "Bearer", "expires_in": 900, "refresh_token": new_refresh(app, user, family) });
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn token(State(app): St, Json(b): Json<Value>) -> Response {
    let (u, p) = (
        b["user"].as_str().unwrap_or(""),
        b["pw"].as_str().unwrap_or(""),
    );
    let (salt, want) = app
        .users
        .get(u)
        .map(|(s, w)| (*s, w.as_str()))
        .unwrap_or(("x", "00"));
    if !ct_eq(pw_hash(salt, p).as_bytes(), want.as_bytes()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response();
    }
    let family = app.refresh.lock().unwrap().len() as u32 + 1;
    token_response(
        &app,
        u,
        if u == "root" { "read admin" } else { "read" },
        family,
    )
}

async fn refresh(State(app): St, Json(b): Json<Value>) -> Response {
    let key = hex(&sha256(
        b["refresh_token"].as_str().unwrap_or("").as_bytes(),
    ));
    let found = app
        .refresh
        .lock()
        .unwrap()
        .get_mut(&key)
        .map(|e| (e.0.clone(), e.1, std::mem::replace(&mut e.2, true)));
    let bad = || {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response()
    };
    match found {
        None => bad(),
        Some((_, family, _)) if app.revoked_families.lock().unwrap().contains(&family) => bad(),
        Some((_, family, true)) => {
            app.revoked_families.lock().unwrap().push(family); // reuse of a consumed token: assume theft, kill the family
            app.log.lock().unwrap().push(format!(
                "refresh token reuse detected: family {family} revoked"
            ));
            bad()
        }
        Some((user, family, false)) => token_response(&app, &user, "read", family),
    }
}

/// Access log: method, path, status and whether credentials were present, NEVER their value.
async fn access_log(State(app): St, req: Request, next: Next) -> Response {
    let line = format!(
        "{} {} auth={}",
        req.method(),
        req.uri().path(),
        if req.headers().contains_key(header::AUTHORIZATION) {
            "present"
        } else {
            "absent"
        }
    );
    let resp = next.run(req).await;
    app.log
        .lock()
        .unwrap()
        .push(format!("{line} -> {}", resp.status().as_u16()));
    resp
}

pub(crate) fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/basic", get(basic))
        .route("/apikey", get(api_key).post(api_key))
        .route("/opaque", get(opaque))
        .route("/jwt/me", get(jwt_me))
        .route("/jwt/admin", get(jwt_admin))
        .route("/auth/token", post(token))
        .route("/auth/refresh", post(refresh))
        .layer(middleware::from_fn_with_state(app.clone(), access_log))
        .with_state(app)
}
