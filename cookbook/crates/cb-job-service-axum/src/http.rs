//! The HTTP layer: the router, a middleware that echoes or makes an `x-request-id`, and one handler per route.
//! Extractor rejections are taken as `Result`s, so they get the API's error shape too.

use std::collections::HashMap;
use std::convert::Infallible;
use std::ops::Bound;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;

use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, PathRejection};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use serde_json::{Value, json};
use tracing::Instrument;

use crate::app::App;
use crate::domain::{Job, Spec};
use crate::errors::ApiError;

pub(crate) fn router(app: App) -> Router {
    Router::new()
        .route("/v1/jobs", post(create_job).get(list_jobs))
        .route("/v1/jobs/{id}", get(get_job))
        .route("/v1/jobs/{id}/cancel", post(cancel_job))
        .route("/v1/jobs/{id}/events", get(job_events))
        // Without these two, axum answers 404 and 405 with an empty body. They come before `layer`, which wraps them.
        .fallback(|| async { ApiError::NoRoute })
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed })
        .layer(middleware::from_fn(request_id))
        .with_state(app)
}

/// Echo a sane client-supplied `x-request-id`, otherwise generate one; log every request inside a span carrying it.
async fn request_id(req: Request, next: Next) -> Response {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("req-{:06}", NEXT.fetch_add(1, SeqCst) + 1));
    let span = tracing::info_span!("request", request_id = %id, method = %req.method(), path = %req.uri().path());
    let mut resp = next.run(req).instrument(span.clone()).await;
    span.in_scope(|| tracing::info!(status = resp.status().as_u16(), "request done"));
    resp.headers_mut().insert(
        "x-request-id",
        HeaderValue::from_str(&id).expect("validated ascii"),
    );
    resp
}

async fn create_job(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>, // taken as a Result so that a rejection also gets our error shape
) -> Result<Response, ApiError> {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| !k.is_empty());
    let key = key.ok_or(ApiError::MissingKey)?;
    let body = body.map_err(|e| ApiError::BadBody(e.status(), e.body_text()))?;
    // serde also reads a struct from an array, such as `["a.png", 640, 480]`, so ask for an object first.
    if body.iter().find(|byte| !b" \t\r\n".contains(byte)) != Some(&b'{') {
        return Err(ApiError::InvalidJson("expected a JSON object".into()));
    }
    let spec: Spec =
        serde_json::from_slice(&body).map_err(|e| ApiError::InvalidJson(e.to_string()))?;
    spec.validate().map_err(ApiError::Validation)?;
    let (view, created) = app.submit(key, spec)?;
    if created {
        let location = format!("/v1/jobs/{}", view["id"]);
        Ok((StatusCode::CREATED, [("location", location)], Json(view)).into_response())
    } else {
        Ok((
            StatusCode::OK,
            [("idempotent-replayed", "true")],
            Json(view),
        )
            .into_response())
    }
}

/// The raw text and the id. A segment axum cannot decode (`%FF`) is just another id that names no job.
fn parse_id(path: Result<Path<String>, PathRejection>) -> Result<(String, u64), ApiError> {
    let Path(raw) = path.map_err(|_| ApiError::NotFound("with an unreadable id".into()))?;
    match raw.parse() {
        Ok(id) => Ok((raw, id)),
        Err(_) => Err(ApiError::NotFound(raw)),
    }
}

async fn get_job(
    State(app): State<App>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, ApiError> {
    let (raw, id) = parse_id(path)?;
    let store = app.store();
    store
        .jobs
        .get(&id)
        .map(|j| Json(j.view()))
        .ok_or(ApiError::NotFound(raw))
}

/// Cursor pagination: `after` is the last id the client has seen. Unlike offsets, it stays correct while new jobs arrive.
async fn list_jobs(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let num = |name: &str, default: u64| -> Result<u64, ApiError> {
        q.get(name).map_or(Ok(default), |v| {
            v.parse()
                .map_err(|_| ApiError::BadQuery(format!("{name}={v}")))
        })
    };
    let limit = num("limit", 10)?.clamp(1, 100) as usize;
    let after = num("after", 0)?;
    let store = app.store();
    // `Excluded(after)`, not `after + 1`: that overflows for `after=u64::MAX`.
    let mut page: Vec<&Job> = store
        .jobs
        .range((Bound::Excluded(after), Bound::Unbounded))
        .map(|(_, j)| j)
        .take(limit + 1)
        .collect();
    let has_more = page.len() > limit;
    page.truncate(limit); // we fetched one extra row just to learn whether another page exists
    let next_after = if has_more {
        page.last().map(|j| j.id)
    } else {
        None
    };
    Ok(Json(
        json!({"items": page.iter().map(|j| j.view()).collect::<Vec<_>>(), "next_after": next_after}),
    ))
}

async fn cancel_job(
    State(app): State<App>,
    path: Result<Path<String>, PathRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (raw, id) = parse_id(path)?;
    let store = app.store();
    let job = store.jobs.get(&id).ok_or(ApiError::NotFound(raw))?;
    if job.status.is_terminal() {
        return Err(ApiError::NotCancellable(job.status.label()));
    }
    job.cancel.send_replace(true);
    // 202: cancellation is requested, the worker applies it asynchronously; clients poll or watch the events.
    Ok((StatusCode::ACCEPTED, Json(job.view())))
}

/// The SSE body: the log as it is now. A named type rather than `impl Stream`, so that `./study.sh --blank` can replace
/// the handler's body with `todo!()` and the crate still compiles.
type Replay = stream::Iter<std::vec::IntoIter<Result<Event, Infallible>>>;

async fn job_events(
    State(app): State<App>,
    path: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
) -> Result<Sse<Replay>, ApiError> {
    let (raw, id) = parse_id(path)?;
    let last: u64 = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let store = app.store();
    let job = store.jobs.get(&id).ok_or(ApiError::NotFound(raw))?;
    let replay: Vec<_> = job
        .events
        .iter()
        .filter(|e| e.id > last)
        .map(|e| {
            Ok(Event::default()
                .id(e.id.to_string())
                .event(e.name)
                .data(e.data.clone()))
        })
        .collect();
    // A replay of what exists now: the response then ends, even if the job is still running.
    Ok(Sse::new(stream::iter(replay)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_that_is_not_a_number_names_no_job() {
        assert_eq!(parse_id(Ok(Path("42".into()))).unwrap(), ("42".into(), 42));
        match parse_id(Ok(Path("abc".into()))) {
            Err(ApiError::NotFound(raw)) => assert_eq!(raw, "abc"),
            other => panic!("{other:?}"),
        }
    }
}
