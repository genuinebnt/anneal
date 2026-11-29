//! Sections 7 to 12: POST with idempotency keys, DELETE, 202 Accepted, bulk results, versioning and `_links`.

use serde_json::{Value, json};

use super::{Demo, new_item};
use crate::transcript::call;

/// 7. POST: 201 + Location, Idempotency-Key, problem+json errors.
pub(crate) async fn post_and_idempotency_keys(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 7. POST: 201 + Location, Idempotency-Key ====");
    let k1 = call(
        &c,
        c.post(u("/v1/items"))
            .header("idempotency-key", "k-100")
            .json(&new_item("widget")),
        "first POST with key",
    )
    .await;
    assert_eq!(k1.status, 201);
    let k2 = call(
        &c,
        c.post(u("/v1/items"))
            .header("idempotency-key", "k-100")
            .json(&new_item("widget")),
        "client retry (timeout?) with same key: same item",
    )
    .await;
    assert_eq!((k2.status, k2.h("location")), (201, k1.h("location")));
    assert_eq!(k2.h("idempotent-replayed"), "true");
    let k3 = call(
        &c,
        c.post(u("/v1/items"))
            .header("idempotency-key", "k-100")
            .json(&new_item("DIFFERENT")),
        "same key, different body => 422",
    )
    .await;
    assert_eq!(k3.status, 422);
    let all = c
        .get(u("/v1/items?limit=50&sort=-id"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        all["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["name"] == "widget")
            .count(),
        1,
        "exactly one widget"
    );
    let m = call(
        &c,
        c.post(u("/v1/items")).body("{nope"),
        "malformed JSON => 400 problem",
    )
    .await;
    assert_eq!(
        m.json()["type"],
        "https://api.example.test/problems/malformed-json"
    );
    let v = call(
        &c,
        c.post(u("/v1/items"))
            .json(&json!({"name": "", "price": "free", "colour": 1})),
        "validation => 422 with error list",
    )
    .await;
    assert_eq!(v.status, 422);
    assert_eq!(v.json()["errors"].as_array().unwrap().len(), 4);
}

/// 8. DELETE is idempotent.
pub(crate) async fn delete_is_idempotent(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 8. DELETE is idempotent ====");
    let d1 = call(&c, c.delete(u("/v1/items/4")), "DELETE").await;
    let d2 = call(&c, c.delete(u("/v1/items/4")), "DELETE again: same outcome").await;
    assert_eq!((d1.status, d2.status), (204, 204));
    assert_eq!(c.get(u("/v1/items/4")).send().await.unwrap().status(), 404);
}

/// 9. 202 Accepted and a status resource to poll.
pub(crate) async fn accepted_and_status_resource(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 9. 202 Accepted + status resource ====");
    let job = call(&c, c.post(u("/v1/reports")), "start a long-running report").await;
    assert_eq!(
        (job.status, job.h("location").as_str()),
        (202, "/v1/jobs/1")
    );
    let mut polls = 0;
    loop {
        polls += 1;
        let s = call(&c, c.get(u(&job.h("location"))), &format!("poll #{polls}")).await;
        if s.json()["status"] == "succeeded" {
            assert!(s.json()["_links"]["result"]["href"].is_string());
            break;
        }
        assert!(polls < 10);
    }
    assert_eq!(polls, 3);
}

/// 10. Bulk create with one result per item (207).
pub(crate) async fn bulk_with_per_item_results(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 10. bulk operations with per-item results (207) ====");
    let b = call(
        &c,
        c.post(u("/v1/bulk/items"))
            .json(&json!({"items": [new_item("b1"), {"name": "bad"}, new_item("b3")]})),
        "bulk create: items 0 and 2 succeed, item 1 fails",
    )
    .await;
    assert_eq!(b.status, 207);
    let st: Vec<u64> = b.json()["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["status"].as_u64().unwrap())
        .collect();
    assert_eq!(st, vec![201, 422, 201]);
}

/// 11. Versioning: URL against header.
pub(crate) async fn versioning_url_vs_header(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 11. versioning: URL vs header ====");
    let v1 = call(
        &c,
        c.get(u("/v1/users/me")),
        "URL versioning: /v1 (deprecated)",
    )
    .await;
    assert_eq!(
        (v1.h("deprecation").as_str(), v1.json()["name"].as_str()),
        ("true", Some("Ada Lovelace"))
    );
    let v2 = call(&c, c.get(u("/v2/users/me")), "URL versioning: /v2").await;
    assert_eq!(v2.json()["first_name"], "Ada");
    let h2 = call(
        &c,
        c.get(u("/users/me"))
            .header("accept", "application/vnd.forge.v2+json"),
        "header versioning: same URL, Accept selects v2",
    )
    .await;
    assert_eq!(
        (h2.h("content-type").as_str(), h2.h("vary").as_str()),
        ("application/vnd.forge.v2+json", "Accept")
    );
    let h1 = call(
        &c,
        c.get(u("/users/me")),
        "header versioning: no Accept => default v1",
    )
    .await;
    assert_eq!(h1.json()["name"], "Ada Lovelace");
    let na = call(
        &c,
        c.get(u("/users/me")).header("accept", "application/xml"),
        "unsupported => 406",
    )
    .await;
    assert_eq!(na.status, 406);
    println!(
        "\n   URL: visible, cacheable, easy to route/curl, but the URL of a resource changes."
    );
    println!(
        "   Header: stable URLs and fine-grained evolution, but invisible in logs/browsers; MUST send `Vary: Accept`."
    );
}

/// 12. HATEOAS-style links.
pub(crate) async fn hateoas_links(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 12. HATEOAS-style links ====");
    let one = c
        .get(u("/v1/items/5"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(one["_links"]["self"]["href"], "/v1/items/5");
    assert_eq!(one["_links"]["delete"]["method"], "DELETE");
    println!("   item 5 links: {}", one["_links"]);
}
