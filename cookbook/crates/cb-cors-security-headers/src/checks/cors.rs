//! CORS on the wire. First a simple request and a preflight against the hand-written layer, with their transcripts.
//! Then the hand-written layer and tower-http's `CorsLayer`, compared header by header on 10 scenarios.

use std::collections::BTreeSet;

use axum::http::Method;
use reqwest::{Client, RequestBuilder};

use super::World;
use crate::app::{ADMIN_ORIGIN, APP_ORIGIN, EVIL};
use crate::browser::{browser_preflight_check, needs_preflight};
use crate::transcript::{Exch, Server, send, title, try_quiet};

/// The CORS-relevant projection of a response: status + normalised (name -> sorted token set).
fn projection(e: &Exch) -> (u16, Vec<(String, BTreeSet<String>)>) {
    let mut out = vec![];
    for name in e
        .headers
        .keys()
        .map(|k| k.as_str().to_string())
        .collect::<BTreeSet<_>>()
    {
        if name.starts_with("access-control-") || name == "vary" {
            let toks = e
                .h(&name)
                .split(',')
                .map(|t| t.trim().to_ascii_lowercase())
                .filter(|t| !t.is_empty())
                .collect();
            out.push((name, toks));
        }
    }
    (e.status.as_u16(), out)
}

type Req<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]); // method, path, headers

fn build(c: &Client, base: &Server, (m, p, hs): Req) -> RequestBuilder {
    let mut rb = c.request(Method::from_bytes(m.as_bytes()).unwrap(), base.url(p));
    for (k, v) in hs {
        rb = rb.header(*k, *v);
    }
    rb
}

pub async fn simple_vs_preflight(w: &World) {
    let (hand, c) = (&w.hand, &w.c);
    title("simple request vs preflight (transcripts from the hand-written layer)");
    println!(
        "needs preflight? GET plain: {} | POST text/plain: {} | POST json: {} | GET+Authorization: {} | PUT: {}\n",
        needs_preflight("GET", &[]),
        needs_preflight("POST", &[("content-type", "text/plain")]),
        needs_preflight("POST", &[("content-type", "application/json")]),
        needs_preflight("GET", &[("authorization", "x")]),
        needs_preflight("PUT", &[])
    );
    assert!(
        !needs_preflight("GET", &[])
            && !needs_preflight("POST", &[("content-type", "text/plain; charset=utf-8")])
    );
    assert!(
        needs_preflight("POST", &[("content-type", "application/json")])
            && needs_preflight("GET", &[("x-api-key", "k")])
            && needs_preflight("PUT", &[])
            && needs_preflight("DELETE", &[])
    );
    let pf = send(
        c,
        c.request(Method::OPTIONS, hand.url("/api/data"))
            .header("origin", APP_ORIGIN)
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "content-type"),
    )
    .await;
    assert_eq!(pf.status.as_u16(), 200);
    assert_eq!(pf.h("access-control-allow-origin"), APP_ORIGIN);
    assert_eq!(pf.h("access-control-max-age"), "600");
    browser_preflight_check(APP_ORIGIN, "POST", &["content-type"], true, &pf)
        .expect("preflight accepted by the browser model");
    let sim = send(c, c.get(hand.url("/api/data")).header("origin", APP_ORIGIN)).await;
    assert_eq!(sim.h("access-control-allow-origin"), APP_ORIGIN);
    assert_eq!(sim.h("access-control-allow-credentials"), "true");
    assert_eq!(sim.h("access-control-expose-headers"), "x-request-id");
    assert!(
        sim.h("vary").to_ascii_lowercase().contains("origin"),
        "Vary: Origin"
    );
    assert_ne!(
        sim.h("access-control-allow-origin"),
        "*",
        "credentials => exact origin"
    );
}

pub async fn compare_layers(w: &World) {
    let (hand, tower, c) = (&w.hand, &w.tower, &w.c);
    title("hand-written CORS vs tower-http CorsLayer: header-by-header on 10 scenarios");
    let post_json = [("origin", APP_ORIGIN), ("content-type", "application/json")];
    let scenarios: Vec<(&str, Req)> = vec![
        (
            "1  simple GET, allowed origin",
            ("GET", "/api/data", &[("origin", APP_ORIGIN)]),
        ),
        (
            "2  simple GET, second allowed origin",
            ("GET", "/api/data", &[("origin", ADMIN_ORIGIN)]),
        ),
        (
            "3  simple GET, foreign origin",
            ("GET", "/api/data", &[("origin", EVIL)]),
        ),
        ("4  GET without Origin (curl)", ("GET", "/api/data", &[])),
        (
            "5  preflight POST + content-type",
            (
                "OPTIONS",
                "/api/data",
                &[
                    ("origin", APP_ORIGIN),
                    ("access-control-request-method", "POST"),
                    ("access-control-request-headers", "content-type"),
                ],
            ),
        ),
        (
            "6  preflight DELETE (not allowed)",
            (
                "OPTIONS",
                "/api/data",
                &[
                    ("origin", APP_ORIGIN),
                    ("access-control-request-method", "DELETE"),
                ],
            ),
        ),
        (
            "7  preflight with unlisted header",
            (
                "OPTIONS",
                "/api/data",
                &[
                    ("origin", APP_ORIGIN),
                    ("access-control-request-method", "GET"),
                    ("access-control-request-headers", "x-evil"),
                ],
            ),
        ),
        (
            "8  preflight, foreign origin",
            (
                "OPTIONS",
                "/api/data",
                &[("origin", EVIL), ("access-control-request-method", "POST")],
            ),
        ),
        (
            "9  actual POST after preflight",
            ("POST", "/api/data", &post_json),
        ),
        (
            "10 origin 'null' / scheme mismatch",
            ("GET", "/api/data", &[("origin", "null")]),
        ),
    ];
    println!(
        "{:<40}{:<28}{:<6}identical?",
        "scenario", "Access-Control-Allow-Origin", "creds"
    );
    for (name, req) in &scenarios {
        let (a, b) = (
            try_quiet(c, build(c, hand, *req)).await,
            try_quiet(c, build(c, tower, *req)).await,
        );
        let (pa, pb) = (projection(&a), projection(&b));
        println!(
            "{name:<40}{:<28}{:<6}{}",
            a.h("access-control-allow-origin"),
            a.h("access-control-allow-credentials"),
            if pa == pb { "yes" } else { "NO" }
        );
        assert_eq!(pa, pb, "scenario {name}:\n hand  = {pa:?}\n tower = {pb:?}");
    }
    let http_origin = send(
        c,
        c.get(tower.url("/api/data"))
            .header("origin", "http://app.example.com"),
    )
    .await;
    assert!(
        http_origin.h("access-control-allow-origin").is_empty(),
        "scheme is part of the origin"
    );
    println!();
    let t = send(
        c,
        c.request(Method::OPTIONS, tower.url("/api/data"))
            .header("origin", APP_ORIGIN)
            .header("access-control-request-method", "PUT"),
    )
    .await;
    println!("(above: the tower-http preflight transcript)\n");
    assert_eq!(t.h("access-control-allow-methods"), "GET,POST,PUT");
}
