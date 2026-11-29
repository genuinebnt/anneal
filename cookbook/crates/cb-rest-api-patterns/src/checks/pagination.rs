//! Sections 1 to 3: offset pagination under writes, cursor pagination, and the whitelist for filters and sorting.

use serde_json::Value;

use super::Demo;
use super::{ids, new_item, next_link};
use crate::transcript::call;

/// 1. Offset pagination shows a row twice after an insert.
pub(crate) async fn offset_pagination_under_writes(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("==== 1. OFFSET pagination under writes: duplicates and skips ====");
    let p1 = call(
        &c,
        c.get(u("/v1/items?sort=-id&limit=3&offset=0")),
        "offset page 1 (newest first)",
    )
    .await;
    assert_eq!(ids(&p1), vec![10, 9, 8]);
    assert!(p1.h("link").contains("rel=\"next\""));
    let created = call(
        &c,
        c.post(u("/v1/items")).json(&new_item("late-arrival")),
        "someone inserts a new item meanwhile",
    )
    .await;
    assert_eq!(
        (created.status, created.h("location").as_str()),
        (201, "/v1/items/11")
    );
    let p2 = call(
        &c,
        c.get(u("/v1/items?sort=-id&limit=3&offset=3")),
        "offset page 2: item 8 appears AGAIN",
    )
    .await;
    assert_eq!(ids(&p2), vec![8, 7, 6]);
    println!(
        "   => offset paging returned 8 twice: {:?} then {:?}",
        ids(&p1),
        ids(&p2)
    );
}

/// 2. Cursor pagination stays stable; offset pagination also skips a row after a delete.
pub(crate) async fn cursor_pagination(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 2. CURSOR (keyset) pagination: stable, with Link headers ====");
    let c1 = call(&c, c.get(u("/v1/feed?limit=3")), "cursor page 1").await;
    assert_eq!(ids(&c1), vec![11, 10, 9]);
    call(
        &c,
        c.post(u("/v1/items")).json(&new_item("another-late")),
        "insert id 12 between the two page fetches",
    )
    .await;
    let next = next_link(&c1).expect("next link");
    let c2 = call(&c, c.get(u(&next)), "cursor page 2: no duplicate, no skip").await;
    assert_eq!(ids(&c2), vec![8, 7, 6]);
    let mut all = ids(&c1);
    let mut cur = next_link(&c2);
    all.extend(ids(&c2));
    while let Some(l) = cur {
        let r = c.get(u(&l)).send().await.unwrap();
        let link = r
            .headers()
            .get("link")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let j: Value = r.json().await.unwrap();
        all.extend(
            j["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["id"].as_u64().unwrap()),
        );
        cur = link.and_then(|l| {
            l.split('<')
                .nth(1)
                .map(|s| s.split('>').next().unwrap().to_string())
        });
    }
    assert_eq!(
        all,
        (1..=11).rev().collect::<Vec<_>>(),
        "walking the cursor chain yields every row exactly once"
    );
    let bad = call(
        &c,
        c.get(u("/v1/feed?cursor=%21%21")),
        "tampered cursor => 400 problem",
    )
    .await;
    assert_eq!(
        (bad.status, bad.h("content-type").as_str()),
        (400, "application/problem+json")
    );
    assert_eq!(
        bad.json()["type"],
        "https://api.example.test/problems/invalid-cursor"
    );

    // offset can also SKIP rows: delete a row of a page already seen
    let o1 = call(
        &c,
        c.get(u("/v1/items?sort=-id&limit=3")),
        "offset page 1 again (12,11,10)",
    )
    .await;
    assert_eq!(ids(&o1), vec![12, 11, 10]);
    call(&c, c.delete(u("/v1/items/11")), "item 11 deleted meanwhile").await;
    let o2 = call(
        &c,
        c.get(u("/v1/items?sort=-id&limit=3&offset=3")),
        "offset page 2: item 9 was SKIPPED",
    )
    .await;
    assert_eq!(ids(&o2), vec![8, 7, 6]);
}

/// 3. Filtering and sorting through a whitelist.
pub(crate) async fn whitelisted_filter_and_sort(d: &Demo) {
    let c = d.c.clone();
    let u = |p: &str| d.srv.url(p);
    println!("\n==== 3. filtering and sorting with a WHITELIST ====");
    let f = call(
        &c,
        c.get(u("/v1/items?category=books&sort=-price&limit=50")),
        "filter + sort",
    )
    .await;
    let prices: Vec<f64> = f.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["price"].as_f64().unwrap())
        .collect();
    assert!(prices.windows(2).all(|w| w[0] >= w[1]) && !prices.is_empty());
    let s = call(
        &c,
        c.get(u("/v1/items?sort=password")),
        "sort by a non-whitelisted field",
    )
    .await;
    assert_eq!(
        (s.status, s.json()["type"].as_str().unwrap()),
        (400, "https://api.example.test/problems/invalid-sort")
    );
    let s = call(&c, c.get(u("/v1/items?filter=1%3D1")), "unknown parameter").await;
    assert_eq!(
        s.json()["type"],
        "https://api.example.test/problems/unknown-parameter"
    );
}
