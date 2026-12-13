//! Work that does not fit in one request. A report answers 202 Accepted with the `Location` of a status resource the
//! client polls. A bulk create answers 207 with one result per item: the batch itself is not atomic.

use axum::{
    body::Bytes,
    extract::{Path, State},
    response::Response,
};
use serde_json::{Value, json};

use crate::store::{Db, Item, problem, reply, validate};

/// Long-running work: 202 + Location of a status resource that the client polls.
pub(crate) async fn start_report(State(db): State<Db>) -> Response {
    let mut g = db.lock().unwrap();
    g.next_job += 1;
    let id = g.next_job;
    g.job_polls.insert(id, 0);
    reply(
        202,
        &[
            ("location", format!("/v1/jobs/{id}")),
            ("retry-after", "1".into()),
        ],
        json!({"status": "queued", "_links": {"status": {"href": format!("/v1/jobs/{id}")}}}),
    )
}
pub(crate) async fn job_status(State(db): State<Db>, Path(id): Path<u64>) -> Response {
    let mut g = db.lock().unwrap();
    let Some(n) = g.job_polls.get_mut(&id) else {
        return problem(404, "not-found", "Job not found", "no such job", json!({}));
    };
    *n += 1;
    if *n < 3 {
        reply(
            200,
            &[("retry-after", "1".into())],
            json!({"status": "running", "progress": *n * 40}),
        )
    } else {
        reply(
            200,
            &[],
            json!({"status": "succeeded", "_links": {"result": {"href": format!("/v1/jobs/{id}/result")}}}),
        )
    }
}

/// Bulk create: independent per-item results inside one 207; the batch itself is NOT atomic.
pub(crate) async fn bulk(State(db): State<Db>, body: Bytes) -> Response {
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return problem(
            400,
            "malformed-json",
            "Malformed JSON",
            "invalid JSON",
            json!({}),
        );
    };
    let Some(arr) = v["items"].as_array() else {
        return problem(
            400,
            "malformed-json",
            "Malformed",
            "`items` array required",
            json!({}),
        );
    };
    let mut g = db.lock().unwrap();
    let mut results = vec![];
    for (i, doc) in arr.iter().enumerate() {
        match validate(doc) {
            Ok(()) => {
                g.next += 1;
                let id = g.next;
                g.items.insert(id, Item { version: 1, doc: doc.clone() });
                results.push(json!({"index": i, "status": 201, "id": id, "location": format!("/v1/items/{id}")}));
            }
            Err(e) => results.push(json!({"index": i, "status": 422, "problem": {"type": "https://api.example.test/problems/validation-failed", "errors": e}})),
        }
    }
    reply(207, &[], json!({"results": results}))
}
