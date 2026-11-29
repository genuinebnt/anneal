//! Who enforces what. The browser model judges real answers from the tower-http server: a foreign origin is blocked
//! from reading, though the server answered with a body. A simple cross-origin POST still runs on the server, so CORS
//! is not CSRF protection. And tower-http refuses to build credentials with a wildcard origin.

use std::sync::atomic::Ordering;

use axum::{Router, http::Method, routing::get};
use tower_http::cors::{Any, CorsLayer};

use super::World;
use crate::app::{APP_ORIGIN, EVIL};
use crate::browser::{browser_preflight_check, browser_response_check};
use crate::hardening::ok;
use crate::transcript::{send, title};

pub async fn browser_vs_server(w: &World) {
    let (tower, tower_app, c) = (&w.tower, &w.tower_app, &w.c);
    title("browser vs server: who enforces what");
    let verdict = |r: Result<(), String>| {
        r.map(|_| "ALLOWED".to_string())
            .unwrap_or_else(|e| format!("BLOCKED ({e})"))
    };
    let ok_resp = send(
        c,
        c.get(tower.url("/api/data")).header("origin", APP_ORIGIN),
    )
    .await;
    println!(
        "GET from {APP_ORIGIN:<26} -> browser: {}",
        verdict(browser_response_check(
            APP_ORIGIN,
            true,
            &ok_resp.h("access-control-allow-origin"),
            &ok_resp.h("access-control-allow-credentials")
        ))
    );
    let evil_resp = send(c, c.get(tower.url("/api/data")).header("origin", EVIL)).await;
    let v = browser_response_check(EVIL, false, &evil_resp.h("access-control-allow-origin"), "");
    println!(
        "GET from {EVIL:<26} -> browser: {}   (server still answered {} with a body)",
        verdict(v.clone()),
        evil_resp.status
    );
    assert!(
        v.is_err() && evil_resp.status == 200 && !evil_resp.body.is_empty(),
        "server answered; the browser withholds it from script"
    );
    let del = send(
        c,
        c.request(Method::OPTIONS, tower.url("/api/data"))
            .header("origin", APP_ORIGIN)
            .header("access-control-request-method", "DELETE"),
    )
    .await;
    let v = browser_preflight_check(APP_ORIGIN, "DELETE", &[], true, &del);
    println!("DELETE preflight -> browser: {}", verdict(v.clone()));
    assert!(v.is_err(), "the actual DELETE would never be sent");
    assert!(
        browser_response_check(APP_ORIGIN, true, "*", "true").is_err(),
        "wildcard + credentials is rejected by browsers"
    );
    assert!(
        browser_response_check(APP_ORIGIN, false, "*", "").is_ok(),
        "wildcard is fine for public, credential-less APIs"
    );
    // The key insight: a "simple" cross-origin POST is EXECUTED even though the origin is not allowed.
    let before = tower_app.writes.load(Ordering::SeqCst);
    let r = send(
        c,
        c.post(tower.url("/api/data"))
            .header("origin", EVIL)
            .header("content-type", "text/plain")
            .body("transfer=100"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 201);
    assert_eq!(
        tower_app.writes.load(Ordering::SeqCst),
        before + 1,
        "side effect happened: CORS is not CSRF protection"
    );
    println!(
        "simple cross-origin POST from {EVIL}: server executed it (writes {before} -> {}); only reading the reply is blocked. Use CSRF tokens / SameSite.",
        before + 1
    );
    println!("curl/reqwest ignore CORS entirely: they got the body above.\n");
}

pub fn wildcard_with_credentials() {
    title("tower-http refuses credentials + wildcard origin");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let bad = std::panic::catch_unwind(|| {
        let _ = Router::<()>::new()
            .route("/", get(ok))
            .layer(CorsLayer::new().allow_origin(Any).allow_credentials(true));
    });
    std::panic::set_hook(prev);
    println!(
        "CorsLayer::new().allow_origin(Any).allow_credentials(true) panicked: {}\n",
        bad.is_err()
    );
    assert!(bad.is_err());
}
