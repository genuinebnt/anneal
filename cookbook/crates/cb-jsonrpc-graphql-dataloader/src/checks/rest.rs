//! Section 4: the same question (author names and book titles) over REST and over GraphQL. REST needs 1 + N requests
//! and sends whole objects; GraphQL needs one and sends what was asked for.

use serde_json::{Value, json};

use super::world::World;
use crate::transcript::{call, quiet};

pub async fn rest_vs_graphql(w: &World) {
    let World { c, srv, .. } = w;
    let q1 = "{ authors { name books { title } } }";
    println!("\n==== 4. REST vs GraphQL on the same data: names + book titles ====");
    quiet(true);
    let (mut reqs, mut rest_bytes) = (0, 0);
    let authors = call(c, c.get(srv.url("/rest/authors")), "").await;
    reqs += 1;
    rest_bytes += authors.body.len();
    let mut titles = vec![];
    for a in authors.json().as_array().unwrap() {
        let b = call(
            c,
            c.get(srv.url(&format!("/rest/authors/{}/books", a["id"]))),
            "",
        )
        .await; // under-fetching: one more round trip per author
        reqs += 1;
        rest_bytes += b.body.len();
        titles.push(json!({"name": a["name"], "books": b.json().as_array().unwrap().iter().map(|x| json!({"title": x["title"]})).collect::<Vec<_>>()}));
    }
    let g = call(
        c,
        c.post(srv.url("/graphql")).json(&json!({"query": q1})),
        "",
    )
    .await;
    quiet(false);
    let gql_bytes = g.body.len();
    println!(
        "   REST:    {reqs} HTTP requests, {rest_bytes} bytes (full author bios and book summaries we never use: OVER-fetching)"
    );
    println!("   GraphQL: 1 HTTP request,  {gql_bytes} bytes (exactly the requested fields)");
    assert_eq!(reqs, 6);
    assert_eq!(
        Value::Array(titles),
        g.json()["data"]["authors"],
        "identical information"
    );
    assert!(gql_bytes * 4 < rest_bytes);
    println!(
        "   (REST can narrow this with `?fields=` / `?expand=books` / a purpose-built endpoint: GraphQL moves that choice to the client,"
    );
    println!(
        "    at the price of query-cost limits, no HTTP caching by URL, and N+1 risks that the DataLoader above has to remove.)"
    );
}
