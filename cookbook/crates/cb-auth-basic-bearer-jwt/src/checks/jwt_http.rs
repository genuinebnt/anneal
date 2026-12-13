//! Sections 5 to 8: JWTs behind the `Claims` extractor, 403 against 401, the refresh token flow, and the access log.

use reqwest::Client;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

use super::{Story, forge, www};
use crate::crypto::b64u_encode;
use crate::jwt::jwt_encode;
use crate::service::{API_KEY, OPAQUE, T0};
use crate::transcript::{send, title};

/// 5. JWTs behind the `Claims` extractor: the attacks over HTTP, and expiry.
pub(crate) async fn jwt_extractor(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    let app = st.app.clone();
    let clock = st.clock.clone();
    title("JWT behind the Claims extractor");
    let me = |c: &Client, t: &str| c.get(srv.url("/jwt/me")).bearer_auth(t);
    let r = send(&c, c.get(srv.url("/jwt/me"))).await;
    assert_eq!(
        (r.status.as_u16(), www(&r)),
        (401, "Bearer realm=\"api\"".to_string()),
        "no credentials: bare challenge"
    );
    let good = app.issue("ann", "read", "cookbook-api", 900);
    let r = send(&c, me(&c, &good)).await;
    assert_eq!(r.status.as_u16(), 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&r.body).unwrap()["sub"],
        "ann"
    );
    let claims_of = |sub: &str, scope: &str, aud: &str| json!({ "iss": "https://auth.cookbook.test", "sub": sub, "aud": aud, "iat": T0, "nbf": T0, "exp": T0 + 900, "scope": scope });
    let k2 = b"second-signing-key-32-bytes-lng";
    let attacks: Vec<(&str, String, &str)> = vec![
        (
            "alg:none",
            forge(
                json!({"alg": "none"}),
                &claims_of("root", "read admin", "cookbook-api"),
                "",
            ),
            "invalid token",
        ),
        (
            "algorithm confusion",
            jwt_encode(
                "k2",
                b"-----BEGIN PUBLIC KEY-----",
                &claims_of("root", "read admin", "cookbook-api"),
            ),
            "invalid token",
        ),
        (
            "tampered payload",
            {
                let p: Vec<&str> = good.split('.').collect();
                format!(
                    "{}.{}.{}",
                    p[0],
                    b64u_encode(
                        claims_of("root", "read admin", "cookbook-api")
                            .to_string()
                            .as_bytes()
                    ),
                    p[2]
                )
            },
            "invalid token",
        ),
        (
            "wrong audience",
            jwt_encode("k2", k2, &claims_of("ann", "read", "other-api")),
            "invalid token",
        ),
        (
            "unknown kid",
            jwt_encode("k9", k2, &claims_of("ann", "read", "cookbook-api")),
            "invalid token",
        ),
    ];
    for (name, tok, desc) in attacks {
        println!("-- attack: {name}");
        let r = send(&c, me(&c, &tok)).await;
        assert_eq!(r.status.as_u16(), 401, "{name}");
        assert!(
            www(&r).contains("error=\"invalid_token\"") && www(&r).contains(desc),
            "{name}: {}",
            www(&r)
        );
    }
    println!("-- expired token");
    clock.fetch_add(901 + 30, Ordering::SeqCst);
    let r = send(&c, me(&c, &good)).await;
    assert_eq!(r.status.as_u16(), 401);
    assert!(www(&r).contains("token expired"));
    clock.store(T0, Ordering::SeqCst);
    st.good = good;
}

/// 6. 403 against 401: a valid token with too small a scope.
pub(crate) async fn insufficient_scope(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    let app = st.app.clone();
    let good = st.good.clone();
    title("403 vs 401: valid token, insufficient scope");
    let r = send(&c, c.get(srv.url("/jwt/admin")).bearer_auth(&good)).await;
    assert_eq!(r.status.as_u16(), 403);
    assert!(www(&r).contains("insufficient_scope"));
    let admin = app.issue("root", "read admin", "cookbook-api", 900);
    assert_eq!(
        send(&c, c.get(srv.url("/jwt/admin")).bearer_auth(&admin))
            .await
            .text(),
        "welcome, admin"
    );
    st.admin = admin;
}

/// 7. The refresh token flow: login, refresh, rotation, reuse detection.
pub(crate) async fn refresh_token_flow(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    let clock = st.clock.clone();
    let me = |c: &Client, t: &str| c.get(srv.url("/jwt/me")).bearer_auth(t);
    title("refresh-token flow: login -> refresh -> rotation -> reuse detection");
    let r = send(
        &c,
        c.post(srv.url("/auth/token"))
            .json(&json!({"user": "ann", "pw": "s3cret"})),
    )
    .await;
    assert_eq!(
        r.h("cache-control"),
        "no-store",
        "token responses must not be cached"
    );
    let t1: Value = serde_json::from_slice(&r.body).unwrap();
    let rt1 = t1["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(
        send(
            &c,
            c.post(srv.url("/auth/token"))
                .json(&json!({"user": "ann", "pw": "nope"}))
        )
        .await
        .status
        .as_u16(),
        401
    );
    clock.fetch_add(800, Ordering::SeqCst);
    let r = send(
        &c,
        c.post(srv.url("/auth/refresh"))
            .json(&json!({"refresh_token": rt1})),
    )
    .await;
    assert_eq!(r.status.as_u16(), 200);
    let t2: Value = serde_json::from_slice(&r.body).unwrap();
    let rt2 = t2["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(rt1, rt2, "refresh tokens are single-use and rotate");
    assert_eq!(
        send(&c, me(&c, t2["access_token"].as_str().unwrap()))
            .await
            .status
            .as_u16(),
        200
    );
    let r = send(
        &c,
        c.post(srv.url("/auth/refresh"))
            .json(&json!({"refresh_token": rt1})),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        401,
        "consumed token replayed: theft suspected"
    );
    let r = send(
        &c,
        c.post(srv.url("/auth/refresh"))
            .json(&json!({"refresh_token": rt2})),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        401,
        "...so even the legitimate successor is revoked, forcing re-login"
    );
}

/// 8. The access log never contains credentials.
pub(crate) async fn access_log_has_no_secrets(st: &mut Story) {
    let app = st.app.clone();
    let (good, admin) = (st.good.clone(), st.admin.clone());
    title("access log never contains credentials");
    let log = app.log.lock().unwrap().clone();
    for l in log
        .iter()
        .filter(|l| l.contains("/jwt/me") || l.contains("/basic"))
        .take(6)
    {
        println!("  {l}");
    }
    let secrets = [
        good.as_str(),
        admin.as_str(),
        "s3cret",
        API_KEY,
        OPAQUE,
        "YW5uOnMzY3JldA",
        "Bearer ",
        "Basic ",
    ];
    for l in &log {
        assert!(
            secrets.iter().all(|s| !l.contains(s)),
            "secret leaked into log line: {l}"
        );
    }
    assert!(
        log.iter().any(|l| l.contains("auth=present"))
            && log.iter().any(|l| l.contains("auth=absent"))
    );
    assert!(log.iter().any(|l| l.contains("reuse detected")));
}
