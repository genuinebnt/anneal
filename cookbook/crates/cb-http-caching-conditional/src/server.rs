//! The server. `/doc` answers 304 to a matching validator, `/cc/{kind}` sends one `Cache-Control` directive each,
//! `/reval/{kind}` sends a 304 with or without a new `Cache-Control`, `/negotiate` varies by `Accept` (and gzip, so by
//! `Accept-Encoding`), `/blob` and `/flaky` serve byte ranges (`/flaky` breaks the connection mid-body), and
//! `/notes/{name}` is a PUT guarded by `If-Match` and `If-None-Match`.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use futures_util::stream;
use tower_http::compression::CompressionLayer;

use crate::sha256::{hex, sha256};
use crate::validators::{etag_of, im_matches, inm_matches, not_modified};
pub(crate) const DOC: &str =
    "The quick brown fox jumps over the lazy dog. Caching makes the web fast.";
const LAST_MODIFIED: &str = "Sun, 06 Nov 1994 08:49:37 GMT";
pub(crate) const BLOB_LEN: usize = 10_000;
const FLAKY_CHUNK: usize = 3_500;
pub(crate) const MAX_NOTES: usize = 100; // axum limits one body (2 MB); nothing else limits how many we keep

pub(crate) fn blob() -> Vec<u8> {
    (0..BLOB_LEN)
        .map(|i| ((i * 7 + i / 256) % 251) as u8)
        .collect()
}

#[derive(Default)]
pub(crate) struct S {
    hits: Mutex<BTreeMap<String, u32>>,
    notes: Mutex<HashMap<String, String>>,
}

impl S {
    fn hit(&self, k: &str) {
        *self.hits.lock().unwrap().entry(k.to_string()).or_default() += 1;
    }
    pub(crate) fn hits(&self, k: &str) -> u32 {
        *self.hits.lock().unwrap().get(k).unwrap_or(&0)
    }
}

type St = State<Arc<S>>;

async fn doc(State(s): St, h: HeaderMap) -> Response {
    s.hit("doc");
    let etag = etag_of(DOC.as_bytes());
    let common = [
        (header::ETAG, etag.clone()),
        (header::LAST_MODIFIED, LAST_MODIFIED.to_string()),
        (header::CACHE_CONTROL, "public, max-age=60".to_string()),
    ];
    if not_modified(&h, &etag, Some(LAST_MODIFIED)) {
        return (StatusCode::NOT_MODIFIED, common).into_response();
    }
    (common, DOC).into_response()
}

async fn cc(State(s): St, Path(kind): Path<String>, h: HeaderMap) -> Response {
    s.hit(&kind);
    let directive = match kind.as_str() {
        "public" => "public, max-age=3600",
        "private" => "private, max-age=60",
        "max-age" => "max-age=60",
        "no-cache" => "no-cache",
        "no-store" => "no-store",
        "immutable" => "public, max-age=31536000, immutable",
        "must-revalidate" => "max-age=30, must-revalidate",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let body = format!("resource {kind} v1");
    let etag = etag_of(body.as_bytes());
    let hdrs = [
        (header::ETAG, etag.clone()),
        (header::CACHE_CONTROL, directive.to_string()),
    ];
    if kind != "no-store" && not_modified(&h, &etag, None) {
        return (StatusCode::NOT_MODIFIED, hdrs).into_response();
    }
    (hdrs, body).into_response()
}

/// A 304 need not repeat `Cache-Control`. "silent" leaves it out; "changed" sends a new one.
async fn reval(Path(kind): Path<String>, h: HeaderMap) -> Response {
    let etag = [(header::ETAG, "\"r1\"")];
    let silent = kind == "silent";
    if !h.contains_key(header::IF_NONE_MATCH) {
        let directive = if silent {
            "no-cache, max-age=60"
        } else {
            "max-age=0"
        };
        return (etag, [(header::CACHE_CONTROL, directive)], "body").into_response();
    }
    let mut response = (StatusCode::NOT_MODIFIED, etag).into_response();
    if !silent {
        let fresh = header::HeaderValue::from_static("max-age=60");
        response.headers_mut().insert(header::CACHE_CONTROL, fresh);
    }
    response
}

/// Content negotiation: the representation depends on `Accept`, so the response says `Vary: Accept`.
async fn negotiate(h: HeaderMap) -> Response {
    let accept = h
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("*/*");
    let (ct, body) = if accept.contains("application/json") {
        (
            "application/json",
            format!(
                "{{\"items\":[{}]}}",
                vec!["\"negotiation-is-fun\""; 80].join(",")
            ),
        )
    } else if accept.contains("text/plain") || accept.contains("*/*") {
        ("text/plain", "negotiation is fun\n".repeat(120))
    } else {
        return (
            StatusCode::NOT_ACCEPTABLE,
            "supported: application/json, text/plain",
        )
            .into_response();
    };
    ([(header::CONTENT_TYPE, ct), (header::VARY, "Accept")], body).into_response()
}

pub(crate) enum Rng {
    Full,
    Part(usize, usize),
    Unsatisfiable,
}

/// Parse a single `bytes=` range. Multi-range or malformed => ignore the header (legal: answer 200).
pub(crate) fn parse_range(v: &str, total: usize) -> Rng {
    let Some((a, b)) = v
        .trim()
        .strip_prefix("bytes=")
        .and_then(|spec| spec.split_once('-'))
    else {
        return Rng::Full;
    };
    // Digits only (`str::parse` also accepts "+5"). A number too big for `usize` is still a very large number.
    // A comma (multi-range) fails this test, so we answer such a request with the whole body.
    let number = |s: &str| {
        let digits = !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        digits.then(|| s.parse::<usize>().unwrap_or(usize::MAX))
    };
    match (number(a), number(b)) {
        // the last n bytes; an empty body has none, so `total - 1` below cannot underflow
        (None, Some(n)) if a.is_empty() => {
            if n == 0 || total == 0 {
                Rng::Unsatisfiable
            } else {
                Rng::Part(total.saturating_sub(n), total - 1)
            }
        }
        (Some(a), Some(b)) if b < a => Rng::Full,
        (Some(a), last) if last.is_some() || b.is_empty() => {
            if a >= total {
                Rng::Unsatisfiable
            } else {
                Rng::Part(a, last.unwrap_or(usize::MAX).min(total - 1))
            }
        }
        _ => Rng::Full,
    }
}

fn serve_blob(method: &Method, h: &HeaderMap, flaky: bool) -> Response {
    let data = blob();
    let etag = etag_of(&data);
    // "Do you still need it at all?" comes before "which part?"
    if not_modified(h, &etag, None) {
        return (StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response();
    }
    // If-Range: only honour Range when the validator still matches, else send the whole new thing.
    let range_ok = h
        .get(header::IF_RANGE)
        .and_then(|v| v.to_str().ok())
        .is_none_or(|v| v == etag);
    let rng = match h.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        // Range means something only for GET (axum also sends HEAD to a GET route)
        Some(r) if range_ok && method == Method::GET => parse_range(r, data.len()),
        _ => Rng::Full,
    };
    let base = [
        (header::ACCEPT_RANGES, "bytes".to_string()),
        (header::ETAG, etag),
        (
            header::HeaderName::from_static("x-sha256"),
            hex(&sha256(&data)),
        ),
    ];
    let (status, start, end) = match rng {
        Rng::Unsatisfiable => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                base,
                [(header::CONTENT_RANGE, format!("bytes */{}", data.len()))],
            )
                .into_response();
        }
        Rng::Part(a, b) => (StatusCode::PARTIAL_CONTENT, a, b),
        Rng::Full => (StatusCode::OK, 0, data.len() - 1),
    };
    let slice = data[start..=end].to_vec();
    let cr = (status == StatusCode::PARTIAL_CONTENT).then(|| {
        (
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{}", data.len()),
        )
    });
    if flaky && slice.len() > FLAKY_CHUNK {
        // Promise the full length, deliver a prefix, then break the connection mid-body.
        let first = bytes::Bytes::copy_from_slice(&slice[..FLAKY_CHUNK]);
        // The pause lets the headers + first bytes reach the client before the break.
        let broken = async {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            Err::<bytes::Bytes, _>(std::io::Error::other("connection reset"))
        };
        let s = futures_util::StreamExt::chain(stream::iter(vec![Ok(first)]), stream::once(broken));
        let mut resp = (
            status,
            base,
            [(header::CONTENT_LENGTH, slice.len().to_string())],
            Body::from_stream(s),
        )
            .into_response();
        if let Some((k, v)) = cr {
            resp.headers_mut().insert(k, v.parse().unwrap());
        }
        return resp;
    }
    let mut resp = (status, base, slice).into_response();
    if let Some((k, v)) = cr {
        resp.headers_mut().insert(k, v.parse().unwrap());
    }
    resp
}

async fn blob_h(method: Method, h: HeaderMap) -> Response {
    serve_blob(&method, &h, false)
}
async fn flaky_h(State(s): St, method: Method, h: HeaderMap) -> Response {
    s.hit("flaky");
    serve_blob(&method, &h, true)
}

/// PUT with preconditions: missing If-Match => 428; mismatch => 412 (lost-update protection).
async fn put_note(State(s): St, Path(name): Path<String>, h: HeaderMap, body: String) -> Response {
    let mut notes = s.notes.lock().unwrap();
    let current = notes.get(&name).map(|b| etag_of(b.as_bytes()));
    // an `If-Match` we cannot read is still a condition, and it matches no version: never drop it
    let im = h.get(header::IF_MATCH).map(|v| v.to_str().unwrap_or(""));
    let inm = h.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
    let created = current.is_none();
    let failed = |why: &'static str| (StatusCode::PRECONDITION_FAILED, why).into_response();
    // 1. If-Match must name the version that is stored now
    match (im, &current) {
        (Some(_), None) => return failed("no such resource"),
        (Some(v), Some(cur)) if !im_matches(v, cur) => {
            return failed("resource changed since you read it");
        }
        _ => {}
    }
    // 2. If-None-Match must NOT match it (`*` matches any stored version)
    if let (Some(v), Some(cur)) = (inm, &current)
        && inm_matches(v, cur)
    {
        return failed("a matching version exists");
    }
    // 3. our own rule, checked whatever else was sent: replacing a note needs If-Match
    if im.is_none() && !created {
        return (StatusCode::PRECONDITION_REQUIRED, "send If-Match").into_response();
    }
    if created && notes.len() >= MAX_NOTES {
        return (StatusCode::INSUFFICIENT_STORAGE, "too many notes").into_response();
    }
    let etag = etag_of(body.as_bytes());
    notes.insert(name, body);
    (
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        [(header::ETAG, etag)],
    )
        .into_response()
}

async fn get_note(State(s): St, Path(name): Path<String>) -> Response {
    match s.notes.lock().unwrap().get(&name) {
        Some(b) => ([(header::ETAG, etag_of(b.as_bytes()))], b.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) fn app(s: Arc<S>) -> Router {
    let plain = Router::new()
        .route("/doc", get(doc))
        .route("/cc/{kind}", get(cc))
        .route("/reval/{kind}", get(reval))
        .route("/blob", get(blob_h))
        .route("/flaky", get(flaky_h))
        .route("/notes/{name}", put(put_note).get(get_note))
        .with_state(s);
    // Only this route is compressed, so Range/ETag behaviour of the others stays byte-exact.
    let negotiated = Router::new()
        .route("/negotiate", get(negotiate))
        .layer(CompressionLayer::new());
    plain.merge(negotiated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_ranges_at_the_edges() {
        assert!(matches!(parse_range("bytes=0-0", 10), Rng::Part(0, 0)));
        assert!(matches!(parse_range("bytes=9-", 10), Rng::Part(9, 9)));
        assert!(matches!(parse_range("bytes=10-", 10), Rng::Unsatisfiable));
        assert!(matches!(parse_range("bytes=-0", 10), Rng::Unsatisfiable));
        assert!(
            matches!(parse_range("bytes=5-2", 10), Rng::Full),
            "backwards is ignored"
        );
        assert!(
            matches!(parse_range("items=0-1", 10), Rng::Full),
            "another unit is ignored"
        );
    }

    #[test]
    fn the_blob_is_the_same_every_time() {
        assert_eq!(blob().len(), BLOB_LEN);
        assert_eq!(blob(), blob());
    }
}
