//! CORS from first principles. `cors_mw` is axum middleware: an exact-match origin allow-list, the one origin echoed
//! (never `*` with credentials), the preflight answered without running the handler, and `Vary` on every response.
//! `tower_cors` builds tower-http's `CorsLayer` from the same settings, so the checks can compare the two.

use std::{sync::Arc, time::Duration};

use axum::{
    extract::{Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::app::{ADMIN_ORIGIN, APP_ORIGIN};

pub(crate) struct CorsCfg {
    origins: Vec<&'static str>,
    methods: Vec<&'static str>,
    headers: Vec<&'static str>,
    credentials: bool,
    max_age: u64,
    expose: Vec<&'static str>,
}

pub(crate) fn cfg() -> CorsCfg {
    CorsCfg {
        origins: vec![APP_ORIGIN, ADMIN_ORIGIN],
        methods: vec!["GET", "POST", "PUT"],
        headers: vec!["content-type", "x-api-key"],
        credentials: true,
        max_age: 600,
        expose: vec!["x-request-id"],
    }
}

fn hv(s: &str) -> HeaderValue {
    HeaderValue::from_str(s).unwrap()
}

pub(crate) async fn cors_mw(State(cfg): State<Arc<CorsCfg>>, req: Request, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let preflight = req.method() == Method::OPTIONS
        && req
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    // Exact string match against the allow-list; "null" and look-alike origins never match.
    let allowed = origin.filter(|o| cfg.origins.contains(&o.as_str()));
    let mut resp = if preflight {
        StatusCode::OK.into_response()
    } else {
        next.run(req).await
    };
    let h = resp.headers_mut();
    if let Some(o) = &allowed {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv(o)); // echo the one origin, never `*` with credentials
    }
    // Like tower-http, the remaining headers are sent regardless; without a matching ACAO the browser ignores them.
    if cfg.credentials {
        h.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, hv("true"));
    }
    if !preflight && !cfg.expose.is_empty() {
        h.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            hv(&cfg.expose.join(",")),
        );
    }
    if preflight {
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            hv(&cfg.methods.join(",")),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            hv(&cfg.headers.join(",")),
        );
        h.insert(header::ACCESS_CONTROL_MAX_AGE, hv(&cfg.max_age.to_string()));
    }
    // The response depends on Origin (and, for preflights, on the requested method/headers): caches must key on them.
    for v in [
        "origin",
        "access-control-request-method",
        "access-control-request-headers",
    ] {
        h.append(header::VARY, hv(v));
    }
    resp
}

pub(crate) fn tower_cors() -> CorsLayer {
    let c = cfg();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(c.origins.iter().map(|o| hv(o))))
        .allow_methods(
            c.methods
                .iter()
                .map(|m| Method::from_bytes(m.as_bytes()).unwrap())
                .collect::<Vec<_>>(),
        )
        .allow_headers(
            c.headers
                .iter()
                .map(|h| HeaderName::from_static(h))
                .collect::<Vec<_>>(),
        )
        .allow_credentials(c.credentials)
        .max_age(Duration::from_secs(c.max_age))
        .expose_headers(
            c.expose
                .iter()
                .map(|h| HeaderName::from_static(h))
                .collect::<Vec<_>>(),
        )
}
