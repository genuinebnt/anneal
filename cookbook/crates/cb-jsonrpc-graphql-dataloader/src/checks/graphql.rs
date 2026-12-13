//! Section 2: the parser on its own, then queries over HTTP with aliases, arguments, variables and defaults, an
//! unknown author, an unknown field, a syntax error and a selection on a scalar.

use serde_json::json;

use super::world::{World, gql};
use crate::parser::{lex, parse};

pub async fn graphql_queries(w: &World) {
    let World { c, srv, .. } = w;
    println!("\n==== 2. GraphQL: parser + exact-shape results ====");
    let d = parse("query Q($n: Int = 2, $id: Int!) { top: authors(first: $n) { id } one: author(id: $id) { name titles: books(limit: 1) { title } } }").unwrap();
    assert_eq!(
        (d.name.as_deref(), d.sel.len(), d.defaults["n"].clone()),
        (Some("Q"), 2, json!(2))
    );
    assert_eq!(d.sel[1].sel[1].alias.as_deref(), Some("titles"));
    assert_eq!(lex("{ a(x: \"hi\") } # comment").unwrap().len(), 8);
    let q = "query Q($n: Int = 2, $id: Int!) {\n  top: authors(first: $n) { id __typename }\n  one: author(id: $id) { name titles: books(limit: 1) { title year } }\n}";
    let r = gql(
        c,
        srv,
        q,
        json!({"id": 3}),
        true,
        "aliases, arguments, variables (default $n = 2), nested selection",
    )
    .await;
    assert_eq!(
        r["data"],
        json!({"top": [{"id": 1, "__typename": "Author"}, {"id": 2, "__typename": "Author"}], "one": {"name": "Grace Hopper", "titles": [{"title": "Book 3", "year": 1940}]}})
    );
    let r = gql(
        c,
        srv,
        q,
        json!({"id": 9, "n": 1}),
        true,
        "variables override the default; unknown author => null",
    )
    .await;
    assert_eq!(
        r["data"],
        json!({"top": [{"id": 1, "__typename": "Author"}], "one": null})
    );
    let r = gql(
        c,
        srv,
        "{ authors { name nope } }",
        json!({}),
        true,
        "unknown field => errors, HTTP 200",
    )
    .await;
    assert_eq!(
        r["errors"][0]["message"],
        "Cannot query field \"nope\" on type \"Author\""
    );
    let r = gql(c, srv, "{ authors { name ", json!({}), true, "syntax error").await;
    assert!(
        r["errors"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Syntax Error")
    );
    let r = gql(
        c,
        srv,
        "{ authors { name { x } } }",
        json!({}),
        true,
        "selection on a scalar",
    )
    .await;
    assert!(
        r["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("scalar")
    );
}
