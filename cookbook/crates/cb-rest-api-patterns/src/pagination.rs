//! Listing the collection two ways. Offset pagination (`?limit&offset`) is simple but shows a row twice after an insert
//! and skips one after a delete. Keyset pagination (`/v1/feed`) hands out an opaque base64url cursor ("everything older
//! than id N") in a `Link: rel="next"` header, so writes between two pages change nothing. Filter and sort parameters
//! go through a whitelist: an unknown field is a 400 and never reaches the query.

use axum::{
    extract::{Query, State},
    response::Response,
};
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::store::{CATS, Db, Item, item_json, parse_usize, problem, reply};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
fn b64e(d: &[u8]) -> String {
    let mut out = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}
fn b64d(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (vec![], 0u32, 0);
    for ch in s.bytes() {
        let v = B64.iter().position(|&c| c == ch)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Offset pagination + filter + sort (whitelisted).
pub(crate) async fn list_offset(
    State(db): State<Db>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    for k in q.keys() {
        if !["limit", "offset", "sort", "category"].contains(&k.as_str()) {
            return problem(
                400,
                "unknown-parameter",
                "Unknown query parameter",
                &format!("`{k}` is not supported"),
                json!({"allowed": ["limit", "offset", "sort", "category"]}),
            );
        }
    }
    let (limit, offset) = match (
        parse_usize(&q, "limit", 5, (1, 50)), // a page of 0 would link to itself
        parse_usize(&q, "offset", 0, (0, 1_000_000)),
    ) {
        (Ok(l), Ok(o)) => (l, o),
        (Err(r), _) | (_, Err(r)) => return r,
    };
    let sort = q.get("sort").map(String::as_str).unwrap_or("id");
    let (field, desc) = (sort.trim_start_matches('-'), sort.starts_with('-'));
    if !["id", "name", "price"].contains(&field) {
        return problem(
            400,
            "invalid-sort",
            "Invalid sort field",
            &format!("cannot sort by `{field}`"),
            json!({"allowed": ["id", "name", "price"]}),
        );
    }
    if let Some(c) = q.get("category")
        && !CATS.contains(&c.as_str())
    {
        return problem(
            400,
            "invalid-filter",
            "Invalid filter",
            &format!("unknown category `{c}`"),
            json!({"allowed": CATS}),
        );
    }
    let g = db.lock().unwrap();
    let mut rows: Vec<(u64, &Item)> = g
        .items
        .iter()
        .filter(|(_, it)| {
            q.get("category")
                .is_none_or(|c| it.doc["category"] == json!(c))
        })
        .map(|(k, v)| (*k, v))
        .collect();
    rows.sort_by(|a, b| match field {
        "name" => a.1.doc["name"].as_str().cmp(&b.1.doc["name"].as_str()),
        "price" => a.1.doc["price"]
            .as_f64()
            .partial_cmp(&b.1.doc["price"].as_f64())
            .unwrap()
            .then(a.0.cmp(&b.0)),
        _ => a.0.cmp(&b.0),
    });
    if desc {
        rows.reverse();
    }
    let total = rows.len();
    let page: Vec<Value> = rows
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(id, it)| item_json(*id, it))
        .collect();
    let rest: String = q
        .iter()
        .filter(|(k, _)| !["limit", "offset"].contains(&k.as_str()))
        .map(|(k, v)| format!("&{k}={v}"))
        .collect();
    let mut links = vec![];
    if offset + limit < total {
        links.push(format!(
            "</v1/items?limit={limit}&offset={}{rest}>; rel=\"next\"",
            offset + limit
        ));
    }
    if offset > 0 {
        links.push(format!(
            "</v1/items?limit={limit}&offset={}{rest}>; rel=\"prev\"",
            offset.saturating_sub(limit)
        ));
    }
    reply(
        200,
        &[
            ("link", links.join(", ")),
            ("x-total-count", total.to_string()),
        ],
        json!({"items": page, "total": total}),
    )
}

/// Keyset (cursor) pagination, newest first. The cursor is opaque to clients.
pub(crate) async fn feed(
    State(db): State<Db>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let limit = match parse_usize(&q, "limit", 3, (1, 50)) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let after = match q.get("cursor") {
        None => u64::MAX,
        Some(c) => match b64d(c)
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|s| s.strip_prefix("id<").and_then(|n| n.parse().ok()))
        {
            Some(n) => n,
            None => {
                return problem(
                    400,
                    "invalid-cursor",
                    "Invalid cursor",
                    "the cursor is malformed or expired",
                    json!({}),
                );
            }
        },
    };
    let g = db.lock().unwrap();
    let mut rows: Vec<_> = g
        .items
        .iter()
        .rev()
        .filter(|(id, _)| **id < after)
        .take(limit + 1)
        .collect();
    let more = rows.len() > limit;
    rows.truncate(limit);
    let mut h = vec![];
    if more {
        h.push((
            "link",
            format!(
                "</v1/feed?limit={limit}&cursor={}>; rel=\"next\"",
                b64e(format!("id<{}", rows.last().unwrap().0).as_bytes())
            ),
        ));
    }
    reply(
        200,
        &h,
        json!({"items": rows.iter().map(|(id, it)| item_json(**id, it)).collect::<Vec<_>>()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_through_base64url() {
        for s in ["id<11", "id<1", "", "id<18446744073709551615"] {
            assert_eq!(b64d(&b64e(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(b64e(b"id<8"), "aWQ8OA");
    }

    #[test]
    fn a_cursor_outside_the_alphabet_does_not_decode() {
        assert_eq!(b64d("!!"), None);
        assert_eq!(b64d("aWQ8OA=="), None, "no padding in base64url cursors");
    }
}
