//! The in-memory store and what every handler shares: the item, the store behind a mutex, validation, ETags, the
//! `_links` of an item, and the two reply builders. Every error is an `application/problem+json` body (RFC 9457) with
//! a stable `type` URI that clients can switch on.

use axum::{body::Body, http::HeaderMap, response::Response};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub(crate) struct Item {
    pub(crate) version: u64,
    pub(crate) doc: Value,
}
#[derive(Default)]
pub(crate) struct Store {
    pub(crate) items: BTreeMap<u64, Item>,
    pub(crate) next: u64,
    pub(crate) idem: HashMap<String, (String, u64, Item)>, // key -> (body, id, the item as first answered)
    pub(crate) job_polls: HashMap<u64, u32>,
    pub(crate) next_job: u64,
}
pub(crate) type Db = Arc<Mutex<Store>>;
pub(crate) const CATS: [&str; 3] = ["tools", "toys", "books"];
const MAX_ITEM_BYTES: usize = 64 * 1024; // of the stored item, however it got there

pub(crate) fn problem(
    status: u16,
    slug: &str,
    title: &str,
    detail: &str,
    extra: Value,
) -> Response {
    let mut b = json!({"type": format!("https://api.example.test/problems/{slug}"), "title": title, "status": status, "detail": detail});
    if let (Some(m), Some(e)) = (b.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    Response::builder()
        .status(status)
        .header("content-type", "application/problem+json")
        .body(Body::from(b.to_string()))
        .unwrap()
}
pub(crate) fn reply(status: u16, headers: &[(&str, String)], body: Value) -> Response {
    let mut b = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, v);
    }
    b.body(Body::from(if body.is_null() {
        String::new()
    } else {
        body.to_string()
    }))
    .unwrap()
}
pub(crate) fn validate(doc: &Value) -> Result<(), Vec<String>> {
    let mut errs = vec![];
    match doc.as_object() {
        None => return Err(vec!["body must be an object".into()]),
        Some(m) => {
            for k in m.keys() {
                if !["name", "price", "category", "tags"].contains(&k.as_str()) {
                    errs.push(format!("unknown field `{k}`"));
                }
            }
        }
    }
    if !doc["name"].as_str().is_some_and(|s| !s.is_empty()) {
        errs.push("`name` must be a non-empty string".into());
    }
    if !doc["price"].as_f64().is_some_and(|p| p >= 0.0) {
        errs.push("`price` must be a number >= 0".into());
    }
    if !doc["category"].as_str().is_some_and(|c| CATS.contains(&c)) {
        errs.push(format!("`category` must be one of {CATS:?}"));
    }
    if !doc["tags"].is_null()
        && !doc["tags"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string))
    {
        errs.push("`tags` must be an array of strings".into());
    }
    if doc.to_string().len() > MAX_ITEM_BYTES {
        errs.push(format!("the item is larger than {MAX_ITEM_BYTES} bytes"));
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}
pub(crate) fn invalid(errs: Vec<String>) -> Response {
    problem(
        422,
        "validation-failed",
        "Validation failed",
        "the item is not valid",
        json!({"errors": errs}),
    )
}
pub(crate) fn etag(id: u64, it: &Item) -> String {
    format!("\"{id}-v{}\"", it.version)
}
pub(crate) fn item_json(id: u64, it: &Item) -> Value {
    let mut v = it.doc.clone();
    let m = v.as_object_mut().unwrap();
    m.insert("id".into(), json!(id));
    m.insert(
        "_links".into(),
        json!({"self": {"href": format!("/v1/items/{id}")}, "collection": {"href": "/v1/items"},
        "delete": {"href": format!("/v1/items/{id}"), "method": "DELETE"}}),
    );
    v
}
pub(crate) fn item_reply(status: u16, id: u64, it: &Item, extra: &[(&str, String)]) -> Response {
    let mut h = vec![("etag", etag(id, it))];
    h.extend(extra.iter().map(|(k, v)| (*k, v.clone())));
    reply(status, &h, item_json(id, it))
}
pub(crate) fn not_found(id: u64) -> Response {
    problem(
        404,
        "not-found",
        "Item not found",
        &format!("no item {id}"),
        json!({}),
    )
}
// The error is the finished reply, handed straight back by the handler: boxing it would buy nothing.
#[allow(clippy::result_large_err)]
pub(crate) fn check_if_match(h: &HeaderMap, current: &str, required: bool) -> Result<(), Response> {
    match h.get("if-match").and_then(|v| v.to_str().ok()) {
        None if required => Err(problem(
            428,
            "precondition-required",
            "Precondition required",
            "send If-Match with the ETag you last read",
            json!({}),
        )),
        None => Ok(()),
        Some(v) if v.trim() == "*" || v.split(',').any(|t| t.trim() == current) => Ok(()),
        Some(_) => Err(problem(
            412,
            "precondition-failed",
            "Precondition failed",
            "the item changed since you read it; GET it again",
            json!({"current_etag": current}),
        )),
    }
}
// The error is the finished reply, handed straight back by the handler: boxing it would buy nothing.
#[allow(clippy::result_large_err)]
pub(crate) fn parse_usize(
    q: &HashMap<String, String>,
    k: &str,
    def: usize,
    (min, max): (usize, usize),
) -> Result<usize, Response> {
    match q.get(k) {
        None => Ok(def),
        Some(s) => s
            .parse::<usize>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| {
                problem(
                    400,
                    "invalid-parameter",
                    "Invalid parameter",
                    &format!("`{k}` must be an integer in {min}..={max}"),
                    json!({"parameter": k}),
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(if_match: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("if-match", if_match.parse().unwrap());
        h
    }

    #[test]
    fn if_match_is_required_for_put_and_must_name_the_current_tag() {
        let status = |r: Result<(), Response>| r.err().map(|r| r.status().as_u16());
        assert_eq!(
            status(check_if_match(&HeaderMap::new(), "\"1-v1\"", true)),
            Some(428)
        );
        assert_eq!(
            status(check_if_match(&HeaderMap::new(), "\"1-v1\"", false)),
            None
        );
        assert_eq!(
            status(check_if_match(&headers("\"1-v0\""), "\"1-v1\"", true)),
            Some(412)
        );
        assert_eq!(
            status(check_if_match(
                &headers("\"1-v0\", \"1-v1\""),
                "\"1-v1\"",
                true
            )),
            None
        );
        assert_eq!(
            status(check_if_match(&headers("*"), "\"1-v1\"", true)),
            None
        );
    }

    #[test]
    fn validation_reports_every_problem_at_once() {
        let errs =
            validate(&json!({"name": "", "price": -1, "category": "cars", "tags": [1], "x": 0}))
                .unwrap_err();
        assert_eq!(errs.len(), 5, "{errs:?}");
        assert!(validate(&json!({"name": "n", "price": 0, "category": "toys"})).is_ok());
    }
}
