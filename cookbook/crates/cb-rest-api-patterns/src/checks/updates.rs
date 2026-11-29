//! Sections 4 to 6: ETags and `If-Match` on PUT, then the two PATCH formats.

use serde_json::json;

use super::Demo;
use crate::patch::{json_patch, merge_patch};
use crate::transcript::call;

/// 4. ETag + If-Match (optimistic concurrency), 304, and PUT idempotency.
pub(crate) async fn etags_and_put(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 4. ETag + If-Match (optimistic concurrency), 304, PUT idempotency ====");
    let g1 = call(&c, c.get(u("/v1/items/1")), "alice reads item 1").await;
    let tag1 = g1.h("etag");
    assert_eq!(tag1, "\"1-v1\"");
    let nm = call(
        &c,
        c.get(u("/v1/items/1")).header("if-none-match", &tag1),
        "conditional GET",
    )
    .await;
    assert_eq!((nm.status, nm.body.len()), (304, 0));
    let mut doc = g1.json();
    doc.as_object_mut().unwrap().remove("id");
    doc.as_object_mut().unwrap().remove("_links");
    doc["price"] = json!(99);
    let no_hdr = call(
        &c,
        c.put(u("/v1/items/1")).json(&doc),
        "PUT without If-Match => 428",
    )
    .await;
    assert_eq!(no_hdr.status, 428);
    let ok = call(
        &c,
        c.put(u("/v1/items/1")).header("if-match", &tag1).json(&doc),
        "alice PUTs with her ETag",
    )
    .await;
    assert_eq!((ok.status, ok.h("etag").as_str()), (200, "\"1-v2\""));
    let mut doc_bob = doc.clone();
    doc_bob["price"] = json!(1);
    let stale = call(
        &c,
        c.put(u("/v1/items/1"))
            .header("if-match", &tag1)
            .json(&doc_bob),
        "bob PUTs with the STALE ETag => 412",
    )
    .await;
    assert_eq!(stale.status, 412);
    assert_eq!(stale.json()["current_etag"], "\"1-v2\"");
    let again = call(
        &c,
        c.put(u("/v1/items/1"))
            .header("if-match", "\"1-v2\"")
            .json(&doc),
        "same PUT repeated: idempotent, ETag unchanged",
    )
    .await;
    assert_eq!((again.status, again.h("etag").as_str()), (200, "\"1-v2\""));
}

/// 5. PATCH with a JSON Merge Patch (RFC 7396).
pub(crate) async fn merge_patch_requests(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 5. PATCH: JSON Merge Patch (RFC 7396) ====");
    // the RFC 7396 appendix example
    let mut t = json!({"a": "b", "c": {"d": "e", "f": "g"}});
    merge_patch(&mut t, &json!({"a": "z", "c": {"f": null}}));
    assert_eq!(t, json!({"a": "z", "c": {"d": "e"}}));
    let mp = call(
        &c,
        c.patch(u("/v1/items/2"))
            .header("content-type", "application/merge-patch+json")
            .body(r#"{"price": 42, "tags": null}"#),
        "merge patch: set price, delete tags (null = remove)",
    )
    .await;
    assert_eq!(mp.status, 200);
    assert_eq!(mp.json()["price"], 42);
    assert!(mp.json().get("tags").is_none());
    let wrong = call(
        &c,
        c.patch(u("/v1/items/2"))
            .header("content-type", "text/plain")
            .body("{}"),
        "wrong media type => 415",
    )
    .await;
    assert_eq!(wrong.status, 415);
    let inv = call(
        &c,
        c.patch(u("/v1/items/2"))
            .header("content-type", "application/merge-patch+json")
            .body(r#"{"price": -5}"#),
        "merge result is validated => 422",
    )
    .await;
    assert_eq!(inv.status, 422);
}

/// 6. PATCH with a JSON Patch (RFC 6902): all or nothing.
pub(crate) async fn json_patch_requests(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 6. PATCH: JSON Patch (RFC 6902), atomic ====");
    let ops = r#"[{"op":"test","path":"/name","value":"item-03"},
        {"op":"replace","path":"/price","value":77},
        {"op":"add","path":"/tags/-","value":"hot"},
        {"op":"copy","from":"/name","path":"/tags/0"},
        {"op":"remove","path":"/tags/1"}]"#;
    let jp = call(
        &c,
        c.patch(u("/v1/items/3"))
            .header("content-type", "application/json-patch+json")
            .body(ops),
        "json patch: test, replace, add, copy, remove",
    )
    .await;
    assert_eq!(jp.status, 200);
    assert_eq!(jp.json()["price"], 77);
    assert_eq!(jp.json()["tags"], json!(["item-03", "hot"]));
    let mv = call(
        &c,
        c.patch(u("/v1/items/3"))
            .header("content-type", "application/json-patch+json")
            .body(r#"[{"op":"move","from":"/tags/0","path":"/tags/1"}]"#),
        "json patch: move",
    )
    .await;
    assert_eq!(mv.json()["tags"], json!(["hot", "item-03"]));
    // all-or-nothing: op 2 fails, op 0 and 1 must NOT be visible afterwards
    let bad_ops = r#"[{"op":"replace","path":"/price","value":1},{"op":"add","path":"/tags/-","value":"x"},{"op":"remove","path":"/nope"}]"#;
    let fail = call(
        &c,
        c.patch(u("/v1/items/3"))
            .header("content-type", "application/json-patch+json")
            .body(bad_ops),
        "json patch with a failing 3rd op => 422, nothing applied",
    )
    .await;
    assert_eq!(
        (fail.status, fail.json()["operation"].as_u64()),
        (422, Some(2))
    );
    let after = call(&c, c.get(u("/v1/items/3")), "item 3 unchanged").await;
    assert_eq!(after.json()["price"], 77);
    assert_eq!(after.json()["tags"], json!(["hot", "item-03"]));
    let tf = call(
        &c,
        c.patch(u("/v1/items/3"))
            .header("content-type", "application/json-patch+json")
            .body(r#"[{"op":"test","path":"/price","value":1}]"#),
        "failed `test` op",
    )
    .await;
    assert_eq!(tf.status, 422);
    // pointer escapes from RFC 6901
    let d = json_patch(
        &json!({"a/b": {"m~n": 1}}),
        &json!([{"op":"replace","path":"/a~1b/m~0n","value":2}]),
    )
    .unwrap();
    assert_eq!(d, json!({"a/b": {"m~n": 2}}));
}
