//! Sections 1 to 4: the happy path, scopes at the resource server, refresh token rotation, and reuse detection.

use serde_json::json;
use std::sync::atomic::Ordering::SeqCst;

use super::Story;
use super::browser::app_login;
use crate::protocol::{AT_TTL, CLIENT_ID};
use crate::transcript::{call, quiet};

/// 1. The happy path: the full redirect chain.
pub(crate) async fn happy_path(st: &mut Story) {
    let env = &st.env;
    println!("==== 1. the happy path: full redirect chain ====");
    let (done, cookie) = app_login(env, "notes:read").await;
    assert_eq!(
        (
            done.status,
            done.json()["logged_in"].clone(),
            done.json()["scope"].clone()
        ),
        (200, json!(true), json!("notes:read"))
    );
    let toks = env.ca.sessions.lock().unwrap()[&cookie]
        .tokens
        .clone()
        .unwrap();
    let (at1, rt1) = (
        toks["access_token"].as_str().unwrap().to_string(),
        toks["refresh_token"].as_str().unwrap().to_string(),
    );
    assert!(at1.starts_with("at_") && rt1.starts_with("rt_") && toks["expires_in"] == 600);
    let r = call(
        &env.c,
        env.c
            .get(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={cookie}")),
        "browser asks the app for notes (app calls the API with the token)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["notes"].clone()),
        (200, json!(["buy milk"]))
    );
    st.cookie = cookie;
    st.at1 = at1;
    st.rt1 = rt1;
}

/// 2. Scope enforcement at the resource server.
pub(crate) async fn scopes_at_the_resource_server(st: &mut Story) {
    let env = &st.env;
    let cookie = st.cookie.clone();
    println!("\n==== 2. scope enforcement at the resource server ====");
    let r = call(
        &env.c,
        env.c
            .post(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={cookie}"))
            .body("pay rent"),
        "write attempt with a read-only token",
    )
    .await;
    assert_eq!(r.status, 403);
    assert_eq!(
        r.h("www-authenticate"),
        "Bearer realm=\"notes\", error=\"insufficient_scope\", scope=\"notes:write\""
    );
    let r = call(
        &env.c,
        env.c.get(env.rs_s.url("/api/notes")),
        "no token at all",
    )
    .await;
    assert_eq!(
        (r.status, r.h("www-authenticate").as_str()),
        (401, "Bearer realm=\"notes\"")
    );
    let r = call(
        &env.c,
        env.c
            .get(env.rs_s.url("/api/notes"))
            .bearer_auth("at_garbage"),
        "garbage token",
    )
    .await;
    assert_eq!(r.status, 401);
    assert!(r.h("www-authenticate").contains("error=\"invalid_token\""));
    println!("\n--- a second login that consents to notes:write ---");
    quiet(true);
    let (_, ck2) = app_login(env, "notes:read notes:write").await;
    quiet(false);
    let r = call(
        &env.c,
        env.c
            .post(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={ck2}"))
            .body("pay rent"),
        "write with a notes:write token",
    )
    .await;
    assert_eq!(r.status, 201);
    assert_eq!(env.rs.notes.lock().unwrap().len(), 2);
    st.ck2 = ck2;
}

/// 3. Access token expiry and refresh token rotation.
pub(crate) async fn refresh_token_rotation(st: &mut Story) {
    let env = &st.env;
    let (cookie, at1, rt1) = (st.cookie.clone(), st.at1.clone(), st.rt1.clone());
    println!("\n==== 3. access token expiry, refresh token ROTATION ====");
    env.clock.fetch_add(AT_TTL + 1, SeqCst);
    let r = call(
        &env.c,
        env.c
            .get(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={cookie}")),
        "10+ minutes later: the app transparently refreshes",
    )
    .await;
    assert_eq!(r.status, 200);
    let toks2 = env.ca.sessions.lock().unwrap()[&cookie]
        .tokens
        .clone()
        .unwrap();
    let (at2, rt2) = (
        toks2["access_token"].as_str().unwrap().to_string(),
        toks2["refresh_token"].as_str().unwrap().to_string(),
    );
    assert!(at2 != at1 && rt2 != rt1, "both tokens rotate");
}

/// 4. Refresh token reuse detection: the whole family is revoked.
pub(crate) async fn refresh_token_reuse_revokes_the_family(st: &mut Story) {
    let env = &st.env;
    let (cookie, ck2, rt1) = (st.cookie.clone(), st.ck2.clone(), st.rt1.clone());
    println!("\n==== 4. refresh token REUSE detection: the whole family is revoked ====");
    let refresh = |rt: String| {
        let env = &env;
        async move {
            call(
                &env.c,
                env.c.post(env.as_s.url("/token")).form(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", rt.as_str()),
                    ("client_id", CLIENT_ID),
                ]),
                "attacker replays the OLD refresh token rt1",
            )
            .await
        }
    };
    let r = refresh(rt1.clone()).await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    assert!(
        r.json()["error_description"]
            .as_str()
            .unwrap()
            .contains("reuse detected")
    );
    let r = call(
        &env.c,
        env.c
            .get(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={cookie}")),
        "the legitimate session is now dead too (access token revoked, rt2 revoked)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (401, Some("reauthentication_required"))
    );
    // the other login (another family) is unaffected
    let r = call(
        &env.c,
        env.c
            .get(env.ca_s.url("/notes"))
            .header("cookie", format!("sid={ck2}")),
        "a different token family is unaffected",
    )
    .await;
    assert_eq!(r.status, 200);
}
