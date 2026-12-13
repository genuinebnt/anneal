//! Two ways to version an API. URL versioning (`/v1`, `/v2`) is visible and easy to route; the old version announces
//! its end with `Deprecation`, `Sunset` and a `successor-version` link. Header versioning keeps one URL and picks the
//! version from `Accept`, so its answer must carry `Vary: Accept`.

use axum::{body::Body, http::HeaderMap, response::Response};
use serde_json::json;

use crate::store::{problem, reply};

// versioning: v1 is deprecated, v2 splits the name; the header strategy serves the same URL.
pub(crate) async fn user_v1() -> Response {
    reply(
        200,
        &[
            ("deprecation", "true".into()),
            ("sunset", "Wed, 01 Jul 2026 00:00:00 GMT".into()),
            ("link", "</v2/users/me>; rel=\"successor-version\"".into()),
        ],
        json!({"name": "Ada Lovelace"}),
    )
}
pub(crate) async fn user_v2() -> Response {
    reply(
        200,
        &[],
        json!({"first_name": "Ada", "last_name": "Lovelace"}),
    )
}
pub(crate) async fn user_negotiated(headers: HeaderMap) -> Response {
    let accept = headers
        .get("accept")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("*/*");
    let (ct, body) = if accept.contains("vnd.forge.v2+json") {
        (
            "application/vnd.forge.v2+json",
            json!({"first_name": "Ada", "last_name": "Lovelace"}),
        )
    } else if accept.contains("vnd.forge.v1+json")
        || accept.contains("*/*")
        || accept.contains("application/json")
    {
        (
            "application/vnd.forge.v1+json",
            json!({"name": "Ada Lovelace"}),
        )
    } else {
        return problem(
            406,
            "not-acceptable",
            "Not acceptable",
            "supported: application/vnd.forge.v1+json, application/vnd.forge.v2+json",
            json!({}),
        );
    };
    Response::builder()
        .status(200)
        .header("content-type", ct)
        .header("vary", "Accept")
        .body(Body::from(body.to_string()))
        .unwrap()
}
