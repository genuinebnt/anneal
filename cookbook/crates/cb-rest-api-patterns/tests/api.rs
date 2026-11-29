//! The public API, used the way a reader would: the two PATCH formats on plain JSON, and the router on a real socket.

use rest_api_patterns::{MAX_PATCH_OPS, app, json_patch, merge_patch};
use serde_json::{Value, json};

#[test]
fn merge_patch_sets_members_and_null_removes_them() {
    let mut doc =
        json!({"title": "Hello", "author": {"given": "John", "family": "Doe"}, "tags": ["a"]});
    merge_patch(
        &mut doc,
        &json!({"title": "Hi", "author": {"family": null}, "tags": null}),
    );
    assert_eq!(doc, json!({"title": "Hi", "author": {"given": "John"}}));
}

#[test]
fn a_json_patch_that_fails_halfway_leaves_the_input_alone() {
    let doc = json!({"n": 1, "l": [1, 2]});
    let ops =
        json!([{"op": "replace", "path": "/n", "value": 2}, {"op": "remove", "path": "/missing"}]);
    let (index, _) = json_patch(&doc, &ops).unwrap_err();
    assert_eq!(index, 1, "the error names the failing operation");
    assert_eq!(doc, json!({"n": 1, "l": [1, 2]}));
    let ok = json_patch(&doc, &json!([{"op": "add", "path": "/l/1", "value": 9}])).unwrap();
    assert_eq!(ok["l"], json!([1, 9, 2]));
}

#[test]
fn a_json_patch_has_an_operation_limit() {
    let one = json!({"op": "test", "path": "/n", "value": 1});
    let at_limit = Value::Array(vec![one.clone(); MAX_PATCH_OPS]);
    assert!(json_patch(&json!({"n": 1}), &at_limit).is_ok());
    let over = Value::Array(vec![one; MAX_PATCH_OPS + 1]);
    assert!(json_patch(&json!({"n": 1}), &over).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_router_serves_items_with_etags_and_problem_json_errors() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app()).await.unwrap() });
    let c = reqwest::Client::builder().no_proxy().build().unwrap();

    let r = c
        .get(format!("http://{addr}/v1/items/1"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["etag"], "\"1-v1\"");
    let item: Value = r.json().await.unwrap();
    assert_eq!(item["name"], "item-01");

    let r = c
        .get(format!("http://{addr}/v1/items/99"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
    assert_eq!(r.headers()["content-type"], "application/problem+json");
    let p: Value = r.json().await.unwrap();
    assert_eq!(p["type"], "https://api.example.test/problems/not-found");
}
