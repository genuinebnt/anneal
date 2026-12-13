//! Section 13: hostile input. Page sizes of 0, a late retry after a delete, and JSON Patches built to blow up memory or
//! the stack.

use serde_json::{Value, json};

use super::{Demo, new_item};
use crate::patch::json_patch;
use crate::transcript::{call, quiet};

/// 13. Hostile input.
pub(crate) async fn hostile_input(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 13. hostile input ====");
    for path in ["/v1/feed?limit=0", "/v1/items?limit=0"] {
        let r = call(&c, c.get(u(path)), "a page size of 0 => 400").await;
        assert_eq!(r.status, 400, "{path}");
    }
    let keyed = || {
        c.post(u("/v1/items"))
            .header("idempotency-key", "k-200")
            .json(&new_item("short-lived"))
    };
    let first = call(&c, keyed(), "POST with a new key").await;
    let location = first.h("location");
    call(&c, c.delete(u(&location)), "the item is deleted").await;
    let replay = call(
        &c,
        keyed(),
        "late retry: the first answer, nothing re-created",
    )
    .await;
    assert_eq!((replay.status, &replay.body), (201, &first.body));
    assert_eq!(c.get(u(&location)).send().await.unwrap().status(), 404);

    let base = json!({"l": [{"a": 1}, {"b": 2}], "": 5, "tags": ["x"]});
    for bad in [
        json!([{"op": "test", "path": "/nothing"}]), // no value
        json!([{"op": "move", "from": "/l/0", "path": "/l/0/x"}]), // into itself
        json!([{"op": "remove", "path": ""}]),       // not the member named ""
        json!([{"op": "add", "path": "/l/+1", "value": 0}]),
        json!([{"op": "add", "path": "/l/01", "value": 0}]),
        json!([{"op": "remove", "path": "/l/+1"}]),
        Value::Array(vec![
            json!({"op": "test", "path": "/l/0/a", "value": 1});
            33
        ]),
        Value::Array(vec![
            json!({"op": "copy", "from": "/tags", "path": "/tags/-"});
            20 // about 4 MB if nothing stopped it
        ]),
    ] {
        assert!(json_patch(&base, &bad).is_err(), "accepted: {bad}");
    }
    // `[[]]`, then copy the whole of it into its own innermost array: 15 small operations, 32768 levels
    let mut deep = vec![json!({"op": "add", "path": "/tags", "value": [[]]})];
    let mut levels = 2;
    for _ in 0..14 {
        let into = format!("/tags{}/-", "/0".repeat(levels - 1));
        deep.push(json!({"op": "copy", "from": "/tags", "path": into}));
        levels *= 2;
    }
    quiet(true);
    let r = call(
        &c,
        c.patch(u("/v1/items/5"))
            .header("content-type", "application/json-patch+json")
            .body(Value::Array(deep).to_string()),
        "a patch that nests the document 32768 deep",
    )
    .await;
    assert_eq!(r.status, 422);
    // each patch is small enough by itself; the item still cannot grow without end
    let grow = json!([{"op": "add", "path": "/tags/-", "value": "x".repeat(40_000)}]).to_string();
    for want in [200, 422, 422] {
        let r = call(
            &c,
            c.patch(u("/v1/items/5"))
                .header("content-type", "application/json-patch+json")
                .body(grow.clone()),
            "grow an item patch by patch",
        )
        .await;
        assert_eq!(r.status, want);
    }
    quiet(false);
    let alive = call(&c, c.get(u("/v1/items/1")), "the server still answers").await;
    assert_eq!(alive.status, 200);
}
