//! RECIPE 305 (web): REST API design patterns, shown as real HTTP transcripts
//! LEVEL: advanced
//! Use in: REST APIs (pagination, PATCH, ETags, async jobs, problem+json).   Run: cargo run --release -p cb-rest-api-patterns
//!
//! What: one in-memory `/v1/items` API (real axum server on 127.0.0.1:0, reqwest client) demonstrating the patterns
//! a production API needs, each with a `curl -v` style transcript and asserts:
//!  * offset pagination breaks under concurrent writes (duplicate after an insert, skipped row after a delete);
//!    keyset/cursor pagination (opaque base64url cursor + `Link: rel="next"`) does not.
//!  * filtering + sorting through a WHITELIST (unknown field => 400, it never reaches the "query layer").
//!  * PUT (replace, idempotent) vs PATCH; JSON Merge Patch (RFC 7396) and JSON Patch (RFC 6902: add/remove/replace/
//!    move/copy/test) written by hand; a JSON Patch is applied to a COPY and committed only if EVERY op succeeds.
//!  * optimistic concurrency: `ETag` + `If-Match` (412 stale write, 428 header missing), `If-None-Match` => 304.
//!  * idempotency: PUT/DELETE are naturally idempotent, POST gets `Idempotency-Key`; 201 + `Location`;
//!    202 Accepted + a status resource for long-running work.
//!  * errors as `application/problem+json` (RFC 9457) with stable `type` URIs clients can switch on.
//!  * versioning: URL (`/v2/..`) vs media-type header (`Accept: application/vnd.forge.v2+json`), compared.
//!  * HATEOAS-style `_links`, and bulk operations answering with per-item results (207 Multi-Status style).
//!
//! LIMITS: a JSON Patch is limited in operations, growth and nesting depth. Without that, a few `copy` operations double the
//! document until memory runs out, or nest it until the stack overflows and the process aborts. An item has a size limit too,
//! so that many patches cannot grow it without end. `test` compares numbers by how they are written (`1` and `1.0` differ,
//! although RFC 6902 calls them equal). `If-None-Match` matches one exact tag only (no list, `*` or `W/`). `Accept` is matched
//! by substring (no `q` values). Idempotency keys and finished report jobs are kept in memory and are never evicted.
//!
//! Why: these are the decisions that are expensive to change once clients exist.
//! COMMON USES: public/partner APIs, mobile backends, admin consoles with infinite scroll, payment-style APIs
//! (Idempotency-Key + ETag), long-running exports/reports, gateways that enforce one stable error contract.
//! Read: https://datatracker.ietf.org/doc/html/rfc9457 , https://datatracker.ietf.org/doc/html/rfc7396 ,
//! https://datatracker.ietf.org/doc/html/rfc6902 , https://datatracker.ietf.org/doc/html/rfc8288 ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/ETag

// Read the modules in the order a request meets them: the PATCH formats (plain functions over JSON), the store and the
// reply helpers every handler shares, then the handlers by topic (pagination, items, jobs, versioning), and `app`
// below, which routes them. The transcript helpers and the checks come last. Each module uses only the ones before it.
mod items; // POST, GET, PUT, PATCH and DELETE of one item
mod jobs; // 202 Accepted + a status resource, and 207 bulk results
mod pagination; // offset against cursor pagination, the filter and sort whitelist
mod patch; // JSON Merge Patch (RFC 7396) and JSON Patch (RFC 6902) by hand
mod store; // the store, validation, ETags, links, problem+json replies
mod transcript; // loopback servers and curl -v style transcripts
mod versioning; // URL against media-type versioning

pub mod checks;

// The public API: the router of the whole API, and the two PATCH formats, which work on any `serde_json::Value`.
use axum::{
    Router,
    routing::{get, post},
};
use serde_json::json;
use std::sync::{Arc, Mutex};

use crate::items::{create, delete_one, get_one, patch_one, put_one};
use crate::jobs::{bulk, job_status, start_report};
use crate::pagination::{feed, list_offset};
use crate::store::{CATS, Db, Item, Store};
use crate::versioning::{user_negotiated, user_v1, user_v2};

pub use patch::{MAX_DOC_DEPTH, MAX_PATCH_GROWTH, MAX_PATCH_OPS, json_patch, merge_patch};

/// The whole API on a fresh in-memory store, seeded with items 1 to 10.
pub fn app() -> Router {
    let db: Db = Arc::new(Mutex::new(Store::default()));
    {
        let mut g = db.lock().unwrap();
        for i in 1..=10u64 {
            g.next = i;
            g.items.insert(i, Item { version: 1, doc: json!({"name": format!("item-{i:02}"), "price": (i * 7) % 13 + 1, "category": CATS[(i % 3) as usize], "tags": ["seed"]}) });
        }
    }
    Router::new()
        .route("/v1/items", get(list_offset).post(create))
        .route(
            "/v1/items/{id}",
            get(get_one)
                .put(put_one)
                .patch(patch_one)
                .delete(delete_one),
        )
        .route("/v1/feed", get(feed))
        .route("/v1/reports", post(start_report))
        .route("/v1/jobs/{id}", get(job_status))
        .route("/v1/bulk/items", post(bulk))
        .route("/v1/users/me", get(user_v1))
        .route("/v2/users/me", get(user_v2))
        .route("/users/me", get(user_negotiated))
        .with_state(db)
}
