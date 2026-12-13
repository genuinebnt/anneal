//! Section 3: the N+1 problem counted in backend calls (6 without the loader, 2 with it; 16 and 3 at three levels),
//! the batched statement the backend sees, and the loader's cache, which lasts one request.

use std::sync::Arc;

use serde_json::json;

use super::world::{World, gql};
use crate::data::Backend;

pub async fn n_plus_one(w: &World) {
    let World { c, srv, data } = w;
    println!("\n==== 3. the N+1 problem and the DataLoader fix ====");
    let q1 = "{ authors { name books { title } } }";
    let naive = gql(
        c,
        srv,
        q1,
        json!({}),
        false,
        "WITHOUT dataloader: books resolved once per author",
    )
    .await;
    let fixed = gql(
        c,
        srv,
        q1,
        json!({}),
        true,
        "WITH dataloader: one batched call",
    )
    .await;
    println!(
        "\n   backend calls: naive = {}, dataloader = {}",
        naive["extensions"]["backend_calls"], fixed["extensions"]["backend_calls"]
    );
    assert_eq!(naive["extensions"]["backend_calls"], 6, "1 + N with N = 5");
    assert_eq!(
        fixed["extensions"]["backend_calls"], 2,
        "authors + ONE batched books query"
    );
    assert_eq!(
        naive["data"], fixed["data"],
        "same answer, fewer round trips"
    );
    assert_eq!(
        fixed["data"]["authors"][0],
        json!({"name": "Ada Lovelace", "books": [{"title": "Book 1"}, {"title": "Book 6"}]})
    );
    // what the backend actually saw
    let be = Arc::new(Backend::new(data.clone()));
    let _ = be.books_for_many(&[1, 2, 3, 4, 5]);
    println!("   one batched statement: {}", be.log.lock().unwrap()[0]);
    let q3 = "{ authors { name books { title author { name } } } }";
    let naive = gql(c, srv, q3, json!({}), false, "three levels, naive").await;
    let fixed = gql(c, srv, q3, json!({}), true, "three levels, dataloaders").await;
    println!(
        "\n   three levels: naive = {} calls, dataloader = {} calls",
        naive["extensions"]["backend_calls"], fixed["extensions"]["backend_calls"]
    );
    assert_eq!(naive["extensions"]["backend_calls"], 16, "1 + 5 + 10");
    assert_eq!(
        fixed["extensions"]["backend_calls"], 3,
        "authors + books batch + authors batch (5 distinct ids for 10 books)"
    );
    assert_eq!(naive["data"], fixed["data"]);
    // per-request cache: the same key twice in one request costs one load
    let dup = gql(
        c,
        srv,
        "{ a: author(id: 1) { books { title } } b: author(id: 1) { books { title } } }",
        json!({}),
        true,
        "same author twice: the loader cache answers the second",
    )
    .await;
    assert_eq!(
        dup["extensions"]["backend_calls"], 3,
        "author(1) x2 + books batch x1 (naive would be 4)"
    );
    assert_eq!(dup["extensions"]["loader_batches"], 1);
    let again = gql(
        c,
        srv,
        "{ author(id: 1) { books { title } } }",
        json!({}),
        true,
        "a NEW request starts with a cold cache (per-request loaders)",
    )
    .await;
    assert_eq!(again["extensions"]["backend_calls"], 2);
}
