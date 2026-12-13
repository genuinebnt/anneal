//! The receiver. It verifies the RAW bytes, parses them only after that, and deduplicates by event id under one lock
//! with the hand-off, so two copies of an event cannot both be handed on. It answers 2xx only once the event is
//! handed on. `hook_naive` is the classic bug: verify a re-serialised value, and genuine deliveries fail.

use std::collections::HashMap;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::sync::{Arc, Mutex, RwLock};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::signature::verify;

/// The receiver's state. The checks rotate `secrets`, swap the `queue`, count `hits`, and set the `fail_*` fields
/// to fake an outage.
pub(crate) struct Rx {
    pub(crate) secrets: RwLock<Vec<String>>,
    clock: Arc<AtomicU64>,
    seen: Mutex<HashMap<String, Bytes>>, // event id -> the body it was accepted with
    pub(crate) queue: mpsc::UnboundedSender<String>,
    pub(crate) hits: AtomicU32,
    pub(crate) fail_left: AtomicU32,
    pub(crate) fail_status: AtomicU32,
    pub(crate) fail_after_processing: AtomicBool, // simulate "processed it, but the ack was lost"
}

impl Rx {
    /// A receiver with one secret, its clock and the queue its worker reads. No outage is set.
    pub(crate) fn new(
        secret: &str,
        clock: Arc<AtomicU64>,
        queue: mpsc::UnboundedSender<String>,
    ) -> Rx {
        Rx {
            secrets: RwLock::new(vec![secret.to_string()]),
            clock,
            seen: Mutex::new(HashMap::new()),
            queue,
            hits: AtomicU32::new(0),
            fail_left: AtomicU32::new(0),
            fail_status: AtomicU32::new(503),
            fail_after_processing: AtomicBool::new(false),
        }
    }
}

fn text(status: u16, msg: &str) -> Response {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(json!({"status": msg}).to_string()))
        .unwrap()
}

pub(crate) fn accept(rx: &Rx, headers: &HeaderMap, body: &Bytes) -> (u16, &'static str) {
    accept_with(rx, headers, body, |id| rx.queue.send(id).is_ok())
}

/// `hand_on` passes the id to whatever does the work, and says whether it took it. A check supplies its own.
pub(crate) fn accept_with(
    rx: &Rx,
    headers: &HeaderMap,
    body: &Bytes,
    hand_on: impl FnOnce(String) -> bool,
) -> (u16, &'static str) {
    let secrets = rx.secrets.read().unwrap().clone();
    // `get` returns the first header of this name; any later one is ignored
    let sig = headers
        .get("webhook-signature")
        .and_then(|v| v.to_str().ok());
    if let Err(e) = verify(&secrets, sig, body, rx.clock.load(SeqCst)) {
        return (400, e);
    }
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return (400, "body is not JSON");
    }; // parse only AFTER verifying
    let Some(id) = v["id"].as_str() else {
        return (400, "missing event id");
    };
    // one lock around "seen?", the hand-off and the mark, so a second copy cannot slip between them
    let mut seen = rx.seen.lock().unwrap();
    match seen.get(id) {
        Some(first) if first == body => return (200, "duplicate ignored"),
        // not a retry of what was accepted: keep the first, and let a person look
        Some(_) => return (409, "known id with another body"),
        None => {}
    }
    if !hand_on(id.to_string()) {
        return (503, "could not hand the event on"); // not marked as seen: the retry must get through
    }
    seen.insert(id.to_string(), body.clone());
    (200, "accepted")
}

pub(crate) async fn hook(State(rx): State<Arc<Rx>>, headers: HeaderMap, body: Bytes) -> Response {
    rx.hits.fetch_add(1, SeqCst);
    let fail = rx
        .fail_left
        .fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1))
        .is_ok();
    let after = rx.fail_after_processing.load(SeqCst);
    if fail && !after {
        return text(rx.fail_status.load(SeqCst) as u16, "simulated outage");
    }
    let (s, m) = accept(&rx, &headers, &body);
    if fail && after {
        return text(500, "ack lost");
    }
    text(s, m)
}

/// THE BUG: verify a re-serialized value instead of the raw bytes. Valid deliveries get rejected.
pub(crate) async fn hook_naive(
    State(rx): State<Arc<Rx>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let reserialized = serde_json::to_string(&v).unwrap();
    let secrets = rx.secrets.read().unwrap().clone();
    let sig = headers
        .get("webhook-signature")
        .and_then(|v| v.to_str().ok());
    match verify(
        &secrets,
        sig,
        reserialized.as_bytes(),
        rx.clock.load(SeqCst),
    ) {
        Ok(()) => text(200, "accepted"),
        Err(e) => text(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature::sign_header;

    fn signed(body: &'static [u8]) -> (HeaderMap, Bytes) {
        let mut h = HeaderMap::new();
        let sig = sign_header(&["s"], 100, body);
        h.insert("webhook-signature", sig.parse().unwrap());
        (h, Bytes::from_static(body))
    }

    #[test]
    fn the_body_is_parsed_only_after_the_signature_passes() {
        let (queue, _worker) = mpsc::unbounded_channel();
        let rx = Rx::new("s", Arc::new(AtomicU64::new(100)), queue);
        let (h, body) = signed(b"not json");
        assert_eq!(accept(&rx, &h, &body), (400, "body is not JSON"));
        let (h, body) = signed(br#"{"type":"x"}"#);
        assert_eq!(accept(&rx, &h, &body), (400, "missing event id"));
        let (_, body) = signed(b"not json");
        assert_eq!(
            accept(&rx, &HeaderMap::new(), &body),
            (400, "missing signature header")
        );
    }
}
