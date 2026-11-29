//! The web app: an anonymous session and a signed preferences cookie on the first visit, login (with rotation),
//! `/me`, a CSRF-protected `/transfer`, and logout, which destroys the session and expires both cookies.

use axum::{
    Form, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{AppendHeaders, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use crate::cookie::{Cookie, SameSite, cookies_of};
use crate::crypto::ct_eq;
use crate::sessions::{Session, Sessions, Why, csrf_token, sign_value, verify_value};

pub(crate) struct App {
    pub(crate) secret: Vec<u8>,
    pub(crate) sessions: Mutex<Sessions>,
    pub(crate) now: Arc<AtomicU64>,
}

type St = State<Arc<App>>;

fn set_cookie_hdr(c: &Cookie) -> (header::HeaderName, String) {
    (header::SET_COOKIE, c.serialize())
}

fn session_cookie(id: &str) -> Cookie {
    Cookie {
        path: Some("/".into()),
        http_only: true,
        same_site: Some(SameSite::Lax),
        ..Cookie::new("sid", id)
    }
}

fn csrf_cookie(app: &App, sid: &str) -> Cookie {
    // Readable by page scripts on purpose (no HttpOnly): JS copies it into the X-CSRF-Token header.
    Cookie {
        path: Some("/".into()),
        same_site: Some(SameSite::Lax),
        ..Cookie::new("csrf", &csrf_token(&app.secret, sid))
    }
}

fn deny(code: StatusCode, state: &'static str, msg: &'static str) -> Response {
    (code, [("x-session-state", state)], msg).into_response()
}

/// Resolve the logged-in (sid, user) or produce the 401 response.
// The error is the finished 401 reply, handed straight back by the handler: boxing it would buy nothing.
#[allow(clippy::result_large_err)]
fn authenticate(app: &App, h: &HeaderMap) -> Result<(String, String), Response> {
    let jar = cookies_of(h);
    let sid = jar
        .get("sid")
        .ok_or_else(|| deny(StatusCode::UNAUTHORIZED, "no-cookie", "login required"))?;
    let now = app.now.load(Ordering::SeqCst);
    let mut ss = app.sessions.lock().unwrap();
    match ss.get(sid, now) {
        Ok(Session { user: Some(u), .. }) => Ok((sid.clone(), u.clone())),
        Ok(_) => Err(deny(
            StatusCode::UNAUTHORIZED,
            "anonymous",
            "login required",
        )),
        Err(Why::Missing) => Err(deny(
            StatusCode::UNAUTHORIZED,
            "unknown-session",
            "login required",
        )),
        Err(Why::IdleExpired) => Err(deny(
            StatusCode::UNAUTHORIZED,
            "idle-expired",
            "session expired",
        )),
        Err(Why::AbsoluteExpired) => Err(deny(
            StatusCode::UNAUTHORIZED,
            "absolute-expired",
            "session expired",
        )),
    }
}

/// Double-submit: header token == cookie token AND the token is the HMAC bound to this session.
fn csrf_ok(app: &App, h: &HeaderMap, sid: &str) -> bool {
    let (Some(hdr), Some(cookie)) = (
        h.get("x-csrf-token").and_then(|v| v.to_str().ok()),
        cookies_of(h).get("csrf").cloned(),
    ) else {
        return false;
    };
    ct_eq(hdr.as_bytes(), cookie.as_bytes())
        && ct_eq(hdr.as_bytes(), csrf_token(&app.secret, sid).as_bytes())
}

async fn index(State(app): St, h: HeaderMap) -> Response {
    let now = app.now.load(Ordering::SeqCst);
    let mut ss = app.sessions.lock().unwrap();
    let have = cookies_of(&h)
        .get("sid")
        .is_some_and(|s| ss.get(s, now).is_ok());
    let prefs = Cookie {
        path: Some("/".into()),
        max_age: Some(86_400 * 365),
        ..Cookie::new("prefs", &sign_value(&app.secret, "theme:dark"))
    };
    if have {
        return ([set_cookie_hdr(&prefs)], "welcome back").into_response();
    }
    let sid = ss.create(None, now); // anonymous session (e.g. a shopping cart)
    (
        AppendHeaders([
            set_cookie_hdr(&session_cookie(&sid)),
            set_cookie_hdr(&prefs),
        ]),
        "welcome, anonymous",
    )
        .into_response()
}

#[derive(Deserialize)]
struct Login {
    user: String,
    pw: String,
}

async fn login(State(app): St, h: HeaderMap, Form(f): Form<Login>) -> Response {
    if !(f.user == "ann" && f.pw == "s3cret") {
        return deny(
            StatusCode::UNAUTHORIZED,
            "bad-credentials",
            "invalid credentials",
        ); // no rotation, no new cookie
    }
    let now = app.now.load(Ordering::SeqCst);
    let old = cookies_of(&h).get("sid").cloned();
    let sid = app
        .sessions
        .lock()
        .unwrap()
        .rotate(old.as_deref(), &f.user, now);
    (
        AppendHeaders([
            set_cookie_hdr(&session_cookie(&sid)),
            set_cookie_hdr(&csrf_cookie(&app, &sid)),
        ]),
        "logged in",
    )
        .into_response()
}

async fn me(State(app): St, h: HeaderMap) -> Response {
    match authenticate(&app, &h) {
        Ok((_, user)) => format!("hello {user}").into_response(),
        Err(r) => r,
    }
}

async fn transfer(State(app): St, h: HeaderMap) -> Response {
    let (sid, user) = match authenticate(&app, &h) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if !csrf_ok(&app, &h, &sid) {
        return (StatusCode::FORBIDDEN, "CSRF token missing or invalid").into_response();
    }
    format!("{user} transferred 100").into_response()
}

async fn logout(State(app): St, h: HeaderMap) -> Response {
    let (sid, _) = match authenticate(&app, &h) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if !csrf_ok(&app, &h, &sid) {
        return (StatusCode::FORBIDDEN, "CSRF token missing or invalid").into_response();
    }
    app.sessions.lock().unwrap().map.remove(&sid);
    let gone = |n: &str| Cookie {
        path: Some("/".into()),
        max_age: Some(0),
        expires: Some(0),
        ..Cookie::new(n, "")
    };
    (
        AppendHeaders([set_cookie_hdr(&gone("sid")), set_cookie_hdr(&gone("csrf"))]),
        "logged out",
    )
        .into_response()
}

async fn prefs(State(app): St, h: HeaderMap) -> Response {
    match cookies_of(&h)
        .get("prefs")
        .and_then(|p| verify_value(&app.secret, p).map(String::from))
    {
        Some(v) => format!("prefs ok: {v}").into_response(),
        None => (StatusCode::BAD_REQUEST, "prefs cookie missing or tampered").into_response(),
    }
}

pub(crate) fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/login", post(login))
        .route("/me", get(me))
        .route("/transfer", post(transfer))
        .route("/logout", post(logout))
        .route("/prefs", get(prefs))
        .with_state(app)
}
