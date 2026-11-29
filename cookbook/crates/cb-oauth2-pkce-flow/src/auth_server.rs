//! The authorization server (`as.test`): `/authorize`, login and consent, `/token` and `/introspect`.
//!
//! `/authorize` checks `client_id` and the EXACT `redirect_uri` before it redirects anywhere: an error before that is
//! shown, never redirected. A code is single use and lives 60 seconds of the virtual clock, its `redirect_uri` must
//! match, and its `code_verifier` must hash to the stored challenge. Replaying a code revokes what it produced. Refresh
//! tokens ROTATE: presenting an old one is treated as theft and revokes the whole token family.

use axum::{
    Form,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

use crate::crypto::ct_eq;
use crate::protocol::{AT_TTL, CODE_TTL, json_resp, oerr, pct, pkce_challenge, rand_b64, redirect};

#[derive(Clone)]
pub(crate) struct AuthReq {
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: String,
    challenge: String,
}
#[derive(Clone)]
pub(crate) struct CodeRec {
    req: AuthReq,
    user: String,
    issued: u64,
    used: bool,
    family: Option<u64>,
}
#[derive(Clone)]
pub(crate) struct AccessRec {
    user: String,
    client: String,
    scope: String,
    exp: u64,
    family: u64,
}
#[derive(Clone)]
pub(crate) struct RefreshRec {
    user: String,
    client: String,
    scope: String,
    family: u64,
    used: bool,
}
pub(crate) struct ClientCfg {
    pub(crate) redirect_uris: Vec<String>,
    pub(crate) scopes: Vec<String>,
}
#[derive(Default)]
pub(crate) struct AsState {
    pub(crate) n: u64,
    pub(crate) rng: u64,
    pub(crate) clients: HashMap<String, ClientCfg>,
    pub(crate) pending: HashMap<String, AuthReq>,
    pub(crate) codes: HashMap<String, CodeRec>,
    pub(crate) access: HashMap<String, AccessRec>,
    pub(crate) refresh: HashMap<String, RefreshRec>,
    pub(crate) revoked: HashMap<u64, bool>,
}
pub(crate) struct As {
    pub(crate) clock: Arc<AtomicU64>,
    pub(crate) st: Mutex<AsState>,
}

fn err_redirect(req_redirect: &str, state: &str, code: &str, desc: &str) -> Response {
    redirect(
        &format!(
            "{req_redirect}?error={code}&error_description={}&state={}",
            pct(desc),
            pct(state)
        ),
        &[],
    )
}

pub(crate) async fn authorize(
    State(a): State<Arc<As>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let g = |k: &str| q.get(k).cloned().unwrap_or_default();
    let mut s = a.st.lock().unwrap();
    // 1. these two errors must NOT redirect: the redirect_uri is not trusted yet
    let Some(cl) = s.clients.get(&g("client_id")) else {
        return oerr(
            400,
            "invalid_request",
            "unknown client_id (not redirecting)",
        );
    };
    if !cl.redirect_uris.contains(&g("redirect_uri")) {
        return oerr(
            400,
            "invalid_request",
            "redirect_uri is not registered for this client (not redirecting)",
        );
    }
    // 2. from here on errors are reported to the (now trusted) redirect_uri
    let (ru, st) = (g("redirect_uri"), g("state"));
    if g("response_type") != "code" {
        return err_redirect(
            &ru,
            &st,
            "unsupported_response_type",
            "only response_type=code",
        );
    }
    let requested: Vec<String> = g("scope")
        .split(' ')
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect();
    if requested.is_empty() || !requested.iter().all(|r| cl.scopes.contains(r)) {
        return err_redirect(
            &ru,
            &st,
            "invalid_scope",
            "scope not allowed for this client",
        );
    }
    if g("code_challenge").is_empty() || g("code_challenge_method") != "S256" {
        return err_redirect(
            &ru,
            &st,
            "invalid_request",
            "PKCE with code_challenge_method=S256 is required",
        );
    }
    s.n += 1;
    let id = format!("req-{}", s.n);
    s.pending.insert(
        id.clone(),
        AuthReq {
            client_id: g("client_id"),
            redirect_uri: ru,
            scope: requested.join(" "),
            state: st,
            challenge: g("code_challenge"),
        },
    );
    redirect(&format!("/consent?req={id}"), &[])
}

pub(crate) async fn consent_page(
    State(a): State<Arc<As>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let s = a.st.lock().unwrap();
    match q.get("req").and_then(|r| s.pending.get(r)) {
        Some(p) => json_resp(
            200,
            &[],
            json!({"page": "login+consent", "client": p.client_id, "wants_scopes": p.scope, "form": ["req", "username", "password", "decision=allow|deny"]}),
        ),
        None => oerr(
            400,
            "invalid_request",
            "unknown or expired authorization request",
        ),
    }
}

pub(crate) async fn consent_submit(
    State(a): State<Arc<As>>,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let g = |k: &str| f.get(k).cloned().unwrap_or_default();
    let now = a.clock.load(SeqCst);
    let mut s = a.st.lock().unwrap();
    let Some(p) = s.pending.get(&g("req")).cloned() else {
        return oerr(400, "invalid_request", "unknown authorization request");
    };
    if g("username") != "alice" || g("password") != "wonderland" {
        return oerr(401, "access_denied", "bad credentials");
    }
    s.pending.remove(&g("req"));
    if g("decision") != "allow" {
        return err_redirect(
            &p.redirect_uri,
            &p.state,
            "access_denied",
            "the user denied the request",
        );
    }
    let mut rng = s.rng ^ s.n.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let code = rand_b64(&mut rng, 24);
    s.rng = rng;
    s.codes.insert(
        code.clone(),
        CodeRec {
            req: p.clone(),
            user: "alice".into(),
            issued: now,
            used: false,
            family: None,
        },
    );
    redirect(
        &format!(
            "{}?code={}&state={}",
            p.redirect_uri,
            pct(&code),
            pct(&p.state)
        ),
        &[],
    )
}

fn issue(
    s: &mut AsState,
    user: &str,
    client: &str,
    scope: &str,
    family: Option<u64>,
    now: u64,
) -> (Value, u64) {
    s.n += 1;
    let fam = family.unwrap_or(s.n);
    let mut rng = s.rng ^ s.n.wrapping_mul(0xD1B54A32D192ED03) | 1;
    let (at, rt) = (
        format!("at_{}", rand_b64(&mut rng, 18)),
        format!("rt_{}", rand_b64(&mut rng, 18)),
    );
    s.rng = rng;
    s.access.insert(
        at.clone(),
        AccessRec {
            user: user.into(),
            client: client.into(),
            scope: scope.into(),
            exp: now + AT_TTL,
            family: fam,
        },
    );
    s.refresh.insert(
        rt.clone(),
        RefreshRec {
            user: user.into(),
            client: client.into(),
            scope: scope.into(),
            family: fam,
            used: false,
        },
    );
    (
        json!({"access_token": at, "token_type": "Bearer", "expires_in": AT_TTL, "refresh_token": rt, "scope": scope}),
        fam,
    )
}

pub(crate) async fn token(
    State(a): State<Arc<As>>,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let g = |k: &str| f.get(k).cloned().unwrap_or_default();
    let now = a.clock.load(SeqCst);
    let mut s = a.st.lock().unwrap();
    if !s.clients.contains_key(&g("client_id")) {
        return oerr(401, "invalid_client", "unknown client");
    }
    let nostore = [
        ("cache-control", "no-store".to_string()),
        ("pragma", "no-cache".to_string()),
    ];
    match g("grant_type").as_str() {
        "authorization_code" => {
            let code = g("code");
            let Some(c) = s.codes.get(&code).cloned() else {
                return oerr(400, "invalid_grant", "unknown authorization code");
            };
            if c.req.client_id != g("client_id") {
                return oerr(400, "invalid_grant", "code was issued to another client");
            }
            if c.used {
                if let Some(fam) = c.family {
                    s.revoked.insert(fam, true);
                }
                return oerr(
                    400,
                    "invalid_grant",
                    "authorization code already used: tokens issued from it are revoked",
                );
            }
            if now.saturating_sub(c.issued) > CODE_TTL {
                return oerr(400, "invalid_grant", "authorization code expired");
            }
            if g("redirect_uri") != c.req.redirect_uri {
                return oerr(
                    400,
                    "invalid_grant",
                    "redirect_uri does not match the authorization request",
                );
            }
            let v = g("code_verifier");
            if !(43..=128).contains(&v.len())
                || !ct_eq(pkce_challenge(&v).as_bytes(), c.req.challenge.as_bytes())
            {
                return oerr(
                    400,
                    "invalid_grant",
                    "PKCE verification failed (code_verifier does not match code_challenge)",
                );
            }
            s.codes.get_mut(&code).unwrap().used = true;
            let (body, fam) = issue(&mut s, &c.user, &c.req.client_id, &c.req.scope, None, now);
            s.codes.get_mut(&code).unwrap().family = Some(fam);
            json_resp(200, &nostore, body)
        }
        "refresh_token" => {
            let rt = g("refresh_token");
            let Some(r) = s.refresh.get(&rt).cloned() else {
                return oerr(400, "invalid_grant", "unknown refresh token");
            };
            if r.client != g("client_id") {
                return oerr(
                    400,
                    "invalid_grant",
                    "refresh token belongs to another client",
                );
            }
            if s.revoked.get(&r.family) == Some(&true) {
                return oerr(400, "invalid_grant", "token family has been revoked");
            }
            if r.used {
                s.revoked.insert(r.family, true); // reuse of a rotated token => assume theft, kill the family
                return oerr(
                    400,
                    "invalid_grant",
                    "refresh token reuse detected: token family revoked",
                );
            }
            s.refresh.get_mut(&rt).unwrap().used = true;
            let (body, _) = issue(&mut s, &r.user, &r.client, &r.scope, Some(r.family), now);
            json_resp(200, &nostore, body)
        }
        _ => oerr(
            400,
            "unsupported_grant_type",
            "use authorization_code or refresh_token",
        ),
    }
}

pub(crate) async fn introspect(
    State(a): State<Arc<As>>,
    headers: HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    if headers.get("x-rs-secret").and_then(|v| v.to_str().ok()) != Some("rs-secret") {
        return oerr(401, "invalid_client", "resource server must authenticate");
    }
    let now = a.clock.load(SeqCst);
    let s = a.st.lock().unwrap();
    match f.get("token").and_then(|t| s.access.get(t)) {
        Some(r) if now < r.exp && s.revoked.get(&r.family) != Some(&true) => json_resp(
            200,
            &[],
            json!({"active": true, "scope": r.scope, "sub": r.user, "client_id": r.client, "exp": r.exp}),
        ),
        _ => json_resp(200, &[], json!({"active": false})),
    }
}
