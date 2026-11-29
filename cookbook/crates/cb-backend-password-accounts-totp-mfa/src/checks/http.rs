//! The HTTP mapping, through an axum router called in process (`oneshot`, no socket): 200 with a hardened cookie, 401
//! for every failure, 423 with `Retry-After` when locked. Then the cost of 100k PBKDF2 iterations, printed, not
//! asserted.

use std::sync::Arc;

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::crypto::pbkdf2_sha256;
use crate::service::{AuthError, LOCK_AFTER, SESSION_TTL, Svc};

pub async fn less_known() {
    println!("== Less known: HTTP mapping (401 uniform, 423 + Retry-After), pre-hash cost timing");
    let svc = Arc::new(Svc::new(1000));
    let t = svc.register("c@x.co", "long enough pw").unwrap().unwrap();
    svc.verify_email(&t).unwrap();
    async fn login(State(s): State<Arc<Svc>>, Json(b): Json<Value>) -> axum::response::Response {
        let r = s.login(
            b["email"].as_str().unwrap_or(""),
            b["password"].as_str().unwrap_or(""),
            b["code"].as_str(),
            None,
            false,
        );
        match r {
            Ok(sess) => (
                StatusCode::OK,
                [(
                    "set-cookie",
                    format!(
                        "sid={}; HttpOnly; Secure; SameSite=Lax; Max-Age={SESSION_TTL}",
                        sess.id
                    ),
                )],
                "ok",
            )
                .into_response(),
            Err(AuthError::Locked { retry_after }) => (
                StatusCode::LOCKED,
                [("retry-after", retry_after.to_string())],
                "locked",
            )
                .into_response(),
            Err(AuthError::MfaRequired) => {
                (StatusCode::UNAUTHORIZED, [("x-mfa", "required")], "mfa").into_response()
            }
            Err(_) => (StatusCode::UNAUTHORIZED, "invalid credentials").into_response(), // never say which part was wrong
        }
    }
    let app = Router::new()
        .route("/login", post(login))
        .with_state(svc.clone());
    let post_login = |email: &'static str, pw: &'static str| {
        let app = app.clone();
        async move {
            let req = axum::http::Request::builder()
                .method("POST")
                .uri("/login")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    json!({"email": email, "password": pw}).to_string(),
                ))
                .unwrap();
            app.oneshot(req).await.unwrap()
        }
    };
    let ok = post_login("c@x.co", "long enough pw").await;
    assert_eq!(ok.status(), 200);
    let cookie = ok.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("Secure") && cookie.contains("SameSite=Lax")
    );
    assert_eq!(
        post_login("ghost@x.co", "long enough pw").await.status(),
        401
    );
    // every failure answers 401, the one that locks the account too: the lock shows only on the next try
    for _ in 0..LOCK_AFTER {
        assert_eq!(post_login("c@x.co", "bad password!").await.status(), 401);
    }
    let locked = post_login("c@x.co", "long enough pw").await;
    assert_eq!(locked.status(), 423);
    assert!(locked.headers().contains_key("retry-after"));
    let t0 = std::time::Instant::now();
    pbkdf2_sha256(b"pw", b"salt", 100_000, 32);
    println!(
        "   100k PBKDF2 iterations took {:?} on this machine (printed, not asserted)",
        t0.elapsed()
    );
}
