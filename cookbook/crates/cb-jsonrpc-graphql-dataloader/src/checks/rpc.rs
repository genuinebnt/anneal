//! Section 1: the examples from the JSON-RPC 2.0 specification, replayed over HTTP: positional and named params,
//! notifications, each error code, batches (empty, invalid, mixed) and a batch of only notifications.

use serde_json::json;

use super::world::World;
use crate::transcript::call;

pub async fn json_rpc(w: &World) {
    let World { c, srv, .. } = w;
    println!("==== 1. JSON-RPC 2.0: the examples from the specification ====");
    let rpc_call = |body: &str, note: &str| {
        let (c, url, body) = (c.clone(), srv.url("/rpc"), body.to_string());
        let note = note.to_string();
        async move {
            call(
                &c,
                c.post(url)
                    .header("content-type", "application/json")
                    .body(body),
                &note,
            )
            .await
        }
    };
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "subtract", "params": [42, 23], "id": 1}"#,
        "positional params",
    )
    .await;
    assert_eq!(r.json(), json!({"jsonrpc": "2.0", "result": 19, "id": 1}));
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "subtract", "params": [23, 42], "id": 2}"#,
        "positional params, swapped",
    )
    .await;
    assert_eq!(r.json(), json!({"jsonrpc": "2.0", "result": -19, "id": 2}));
    let r = rpc_call(r#"{"jsonrpc": "2.0", "method": "subtract", "params": {"subtrahend": 23, "minuend": 42}, "id": 3}"#, "named params").await;
    assert_eq!(r.json(), json!({"jsonrpc": "2.0", "result": 19, "id": 3}));
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "update", "params": [1,2,3,4,5]}"#,
        "notification: no id => no response body",
    )
    .await;
    assert_eq!((r.status, r.body.len()), (204, 0));
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "foobar", "id": "1"}"#,
        "method not found",
    )
    .await;
    assert_eq!(
        r.json(),
        json!({"jsonrpc": "2.0", "error": {"code": -32601, "message": "Method not found"}, "id": "1"})
    );
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "foobar, "params": "bar", "baz]"#,
        "invalid JSON",
    )
    .await;
    assert_eq!(
        r.json(),
        json!({"jsonrpc": "2.0", "error": {"code": -32700, "message": "Parse error"}, "id": null})
    );
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": 1, "params": "bar"}"#,
        "invalid Request object",
    )
    .await;
    assert_eq!(
        r.json(),
        json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Invalid Request"}, "id": null})
    );
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "subtract", "params": [1], "id": 4}"#,
        "invalid params",
    )
    .await;
    assert_eq!(r.json()["error"]["code"], -32602);
    let r = rpc_call(
        r#"{"jsonrpc": "2.0", "method": "crash", "id": 5}"#,
        "internal error",
    )
    .await;
    assert_eq!(r.json()["error"]["code"], -32603);
    let r = rpc_call(r#"[{"jsonrpc": "2.0", "method": "sum", "params": [1,2,4], "id": "1"}, {"jsonrpc": "2.0", "method"]"#, "batch with invalid JSON").await;
    assert_eq!(r.json()["error"]["code"], -32700);
    let r = rpc_call("[]", "empty batch").await;
    assert_eq!(
        r.json(),
        json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "Invalid Request"}, "id": null})
    );
    let r = rpc_call("[1]", "batch with one invalid element").await;
    assert_eq!(
        r.json(),
        json!([{"jsonrpc": "2.0", "error": {"code": -32600, "message": "Invalid Request"}, "id": null}])
    );
    let r = rpc_call("[1,2,3]", "batch with three invalid elements").await;
    assert_eq!(r.json().as_array().unwrap().len(), 3);
    let batch = r#"[
        {"jsonrpc": "2.0", "method": "sum", "params": [1,2,4], "id": "1"},
        {"jsonrpc": "2.0", "method": "notify_hello", "params": [7]},
        {"jsonrpc": "2.0", "method": "subtract", "params": [42,23], "id": "2"},
        {"foo": "boo"},
        {"jsonrpc": "2.0", "method": "foo.get", "params": {"name": "myself"}, "id": "5"},
        {"jsonrpc": "2.0", "method": "get_data", "id": "9"}]"#;
    let r = rpc_call(
        batch,
        "the spec's mixed batch: 6 requests, 1 notification => 5 responses",
    )
    .await;
    assert_eq!(
        r.json(),
        json!([
        {"jsonrpc": "2.0", "result": 7, "id": "1"},
        {"jsonrpc": "2.0", "result": 19, "id": "2"},
        {"jsonrpc": "2.0", "error": {"code": -32600, "message": "Invalid Request"}, "id": null},
        {"jsonrpc": "2.0", "error": {"code": -32601, "message": "Method not found"}, "id": "5"},
        {"jsonrpc": "2.0", "result": ["hello", 5], "id": "9"}])
    );
    let r = rpc_call(r#"[{"jsonrpc": "2.0", "method": "notify_sum", "params": [1,2,4]}, {"jsonrpc": "2.0", "method": "notify_hello", "params": [7]}]"#, "batch of only notifications").await;
    assert_eq!((r.status, r.body.len()), (204, 0));
}
