//! One item: POST (201 + `Location`, with an optional `Idempotency-Key`), GET (304 on `If-None-Match`), PUT (a full
//! replace that needs `If-Match`), PATCH (merge patch or JSON Patch, chosen by media type) and DELETE (204 whether or
//! not the item existed: the end state is the same).

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{Value, json};

use crate::patch::{json_patch, merge_patch};
use crate::store::{
    Db, Item, check_if_match, etag, invalid, item_reply, not_found, problem, reply, validate,
};

pub(crate) async fn create(State(db): State<Db>, headers: HeaderMap, body: Bytes) -> Response {
    let text = String::from_utf8_lossy(&body).to_string();
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        return problem(
            400,
            "malformed-json",
            "Malformed JSON",
            "request body is not valid JSON",
            json!({}),
        );
    };
    if let Err(e) = validate(&doc) {
        return invalid(e);
    }
    let mut g = db.lock().unwrap();
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if let Some(k) = &key
        && let Some((orig, id, it)) = g.idem.get(k).cloned()
    {
        if orig != text {
            return problem(
                422,
                "idempotency-key-reuse",
                "Idempotency key reused",
                "this key was used with a different request body",
                json!({}),
            );
        }
        // the stored answer, not the live item: it may have been changed or deleted since
        return item_reply(
            201,
            id,
            &it,
            &[
                ("location", format!("/v1/items/{id}")),
                ("idempotent-replayed", "true".into()),
            ],
        );
    }
    g.next += 1;
    let id = g.next;
    let it = Item { version: 1, doc };
    g.items.insert(id, it.clone());
    if let Some(k) = key {
        g.idem.insert(k, (text, id, it.clone()));
    }
    item_reply(201, id, &it, &[("location", format!("/v1/items/{id}"))])
}

pub(crate) async fn get_one(
    State(db): State<Db>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Response {
    let g = db.lock().unwrap();
    let Some(it) = g.items.get(&id) else {
        return not_found(id);
    };
    if headers.get("if-none-match").and_then(|v| v.to_str().ok()) == Some(etag(id, it).as_str()) {
        return reply(304, &[("etag", etag(id, it))], Value::Null);
    }
    item_reply(200, id, it, &[])
}

pub(crate) async fn put_one(
    State(db): State<Db>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(doc) = serde_json::from_slice::<Value>(&body) else {
        return problem(
            400,
            "malformed-json",
            "Malformed JSON",
            "invalid JSON",
            json!({}),
        );
    };
    let mut g = db.lock().unwrap();
    let Some(it) = g.items.get_mut(&id) else {
        return not_found(id);
    };
    if let Err(r) = check_if_match(&headers, &etag(id, it), true) {
        return r;
    }
    if let Err(e) = validate(&doc) {
        return invalid(e);
    }
    if it.doc != doc {
        it.doc = doc;
        it.version += 1;
    } // same PUT twice => same state, same ETag
    item_reply(200, id, it, &[])
}

pub(crate) async fn patch_one(
    State(db): State<Db>,
    Path(id): Path<u64>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let Ok(patch) = serde_json::from_slice::<Value>(&body) else {
        return problem(
            400,
            "malformed-json",
            "Malformed JSON",
            "invalid JSON",
            json!({}),
        );
    };
    let mut g = db.lock().unwrap();
    let Some(it) = g.items.get_mut(&id) else {
        return not_found(id);
    };
    if let Err(r) = check_if_match(&headers, &etag(id, it), false) {
        return r;
    }
    let new_doc = if ct.starts_with("application/merge-patch+json") {
        let mut d = it.doc.clone();
        merge_patch(&mut d, &patch);
        d
    } else if ct.starts_with("application/json-patch+json") {
        match json_patch(&it.doc, &patch) {
            Ok(d) => d,
            Err((i, m)) => {
                return problem(
                    422,
                    "patch-failed",
                    "Patch failed",
                    &m,
                    json!({"operation": i, "applied": 0}),
                );
            }
        }
    } else {
        return problem(
            415,
            "unsupported-media-type",
            "Unsupported media type",
            "use application/merge-patch+json or application/json-patch+json",
            json!({}),
        );
    };
    if let Err(e) = validate(&new_doc) {
        return invalid(e);
    }
    if it.doc != new_doc {
        it.doc = new_doc;
        it.version += 1;
    }
    item_reply(200, id, it, &[])
}

pub(crate) async fn delete_one(State(db): State<Db>, Path(id): Path<u64>) -> Response {
    db.lock().unwrap().items.remove(&id); // 204 whether or not it existed: the END STATE is the same
    reply(204, &[], Value::Null)
}
