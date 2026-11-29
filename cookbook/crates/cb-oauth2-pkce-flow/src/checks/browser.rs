//! The "browser": it follows redirects one hop at a time and prints each hop, and keeps the app's session cookie. The
//! helpers drive a whole login through the app, or talk to the authorization server directly as a PKCE client.

use reqwest::Client;
use std::sync::{Arc, atomic::AtomicU64};

use crate::client_app::Ca;
use crate::protocol::{CLIENT_ID, pct, pkce_challenge};
use crate::resource_server::Rs;
use crate::transcript::{Resp, Srv, call, quiet};

pub(crate) struct Env {
    pub(crate) c: Client,
    pub(crate) as_s: Srv,
    pub(crate) rs_s: Srv,
    pub(crate) ca_s: Srv,
    pub(crate) rs: Arc<Rs>,
    pub(crate) ca: Arc<Ca>,
    pub(crate) clock: Arc<AtomicU64>,
}

/// Follow redirects one hop at a time (printing each). Stops at a non-redirect or when the next hop starts with `stop_at`.
pub(crate) async fn browse(
    env: &Env,
    mut url: String,
    cookie: &mut Option<String>,
    stop_at: &str,
) -> (Resp, String) {
    for hop in 1..=10 {
        let mut rb = env.c.get(&url);
        if url.starts_with(&env.ca_s.url(""))
            && let Some(ck) = cookie.as_ref()
        {
            rb = rb.header("cookie", format!("sid={ck}"));
        }
        let r = call(&env.c, rb, &format!("browser hop {hop}")).await;
        if let Some(sc) = r.headers.get("set-cookie").and_then(|v| v.to_str().ok()) {
            *cookie = sc
                .strip_prefix("sid=")
                .and_then(|s| s.split(';').next())
                .map(str::to_string);
        }
        if !(300..400).contains(&r.status) {
            return (r, url);
        }
        let loc = r.h("location");
        let next = reqwest::Url::parse(&url)
            .unwrap()
            .join(&loc)
            .unwrap()
            .to_string();
        if !stop_at.is_empty() && next.contains(stop_at) {
            return (r, url);
        }
        url = next;
    }
    panic!("redirect loop");
}
pub(crate) async fn submit_consent(env: &Env, req_id: &str, decision: &str, note: &str) -> Resp {
    call(
        &env.c,
        env.c.post(env.as_s.url("/consent")).form(&[
            ("req", req_id),
            ("username", "alice"),
            ("password", "wonderland"),
            ("decision", decision),
        ]),
        note,
    )
    .await
}
pub(crate) fn req_id(url: &str) -> String {
    url.split("req=").nth(1).unwrap().to_string()
}
pub(crate) fn qp(url: &str, k: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(a, _)| a == k)
        .map(|(_, v)| v.into_owned())
}

/// Full login through the client app: /start -> as /authorize -> /consent -> callback. Returns (callback response, cookie).
pub(crate) async fn app_login(env: &Env, scope: &str) -> (Resp, String) {
    let mut cookie = None;
    let start = format!("{}?scope={}", env.ca_s.url("/start"), pct(scope));
    let (consent, last) = browse(env, start, &mut cookie, "").await;
    assert_eq!(consent.status, 200, "consent page");
    let cb = submit_consent(
        env,
        &req_id(&last),
        "allow",
        "user logs in and clicks Allow",
    )
    .await;
    assert_eq!(cb.status, 302);
    let (done, _) = browse(env, cb.h("location"), &mut cookie, "").await;
    (done, cookie.unwrap())
}

/// Drive the AS directly as a PKCE client (no app): returns the callback Location.
pub(crate) async fn direct_authorize(
    env: &Env,
    verifier: &str,
    state: &str,
    scope: &str,
    redirect_uri: &str,
) -> String {
    quiet(true);
    let mut ck = None;
    let url = format!(
        "{}/authorize?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        env.as_s.url(""),
        pct(redirect_uri),
        pct(scope),
        pct(state),
        pct(&pkce_challenge(verifier))
    );
    let (_, last) = browse(env, url, &mut ck, "").await;
    let r = submit_consent(env, &req_id(&last), "allow", "").await;
    quiet(false);
    assert_eq!(r.status, 302);
    r.h("location")
}
pub(crate) async fn exchange(
    env: &Env,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
    note: &str,
) -> Resp {
    call(
        &env.c,
        env.c.post(env.as_s.url("/token")).form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", CLIENT_ID),
            ("code_verifier", verifier),
        ]),
        note,
    )
    .await
}
