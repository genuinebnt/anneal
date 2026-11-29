//! Sections 1 to 5: one request through both legs, hop-by-hop headers, `X-Forwarded-*` trust, `X-Request-Id`, and
//! streaming.

use futures_util::StreamExt;
use serde_json::Value;
use std::net::IpAddr;

use super::{Lab, served_by, show_leg2};
use crate::transcript::call;
use crate::upstream::{Fwd, real_client_ip};

/// 1. One request through the proxy, both legs.
pub(crate) async fn both_legs(lab: &mut Lab) {
    let c = lab.c.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("==== 1. one request through the proxy, both legs ====");
    let r = call(
        &c,
        c.get(p("/api/items?limit=2&sort=name"))
            .header("host", "shop.example.com")
            .header("accept", "application/json")
            .header("x-forwarded-for", "6.6.6.6"),
        "leg 1: client -> proxy (client forges X-Forwarded-For)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["uri"].as_str(), served_by(&r).as_str()),
        (200, Some("/api/items?limit=2&sort=name"), "b1")
    );
    show_leg2(&r);
    let h = &r.json()["headers"];
    assert_eq!(
        h["x-forwarded-for"], "127.0.0.1",
        "forged value discarded, replaced by the socket peer"
    );
    assert_eq!(
        (
            h["x-forwarded-host"].as_str(),
            h["x-forwarded-proto"].as_str(),
            h["via"].as_str()
        ),
        (
            Some("shop.example.com"),
            Some("http"),
            Some("1.1 forge-proxy")
        )
    );
    assert_eq!(
        h["forwarded"],
        "for=127.0.0.1;proto=http;host=\"shop.example.com\""
    );
    assert_eq!(r.h("x-request-id"), "req-0001");
    assert_eq!(h["x-request-id"], "req-0001", "same id on both legs");
}

/// 2. Hop-by-hop headers are stripped in both directions.
pub(crate) async fn hop_by_hop_headers(lab: &mut Lab) {
    let c = lab.c.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 2. hop-by-hop headers are stripped (both directions) ====");
    let r = call(
        &c,
        c.get(p("/hop"))
            .header("connection", "keep-alive, x-secret-hop")
            .header("x-secret-hop", "leak")
            .header("keep-alive", "timeout=99")
            .header("te", "trailers")
            .header("upgrade", "websocket")
            .header("proxy-authorization", "Basic c2VjcmV0")
            .header("x-end-to-end", "kept"),
        "request carrying hop-by-hop headers",
    )
    .await;
    let h = &r.json()["headers"];
    for gone in [
        "x-secret-hop",
        "keep-alive",
        "te",
        "upgrade",
        "proxy-authorization",
    ] {
        assert!(h.get(gone).is_none(), "{gone} must not reach the backend");
    }
    assert_eq!(h["x-end-to-end"], "kept");
    assert!(
        r.headers.get("keep-alive").is_none() && r.headers.get("proxy-authenticate").is_none(),
        "response hop-by-hop headers removed"
    );
    assert_eq!(r.h("x-app"), "v1");
    println!(
        "   stripped: connection-named x-secret-hop, keep-alive, te, upgrade, proxy-authorization; kept: x-end-to-end (and x-app in the response)"
    );
}

/// 3. X-Forwarded-* trust: never believe the client.
pub(crate) async fn forwarded_headers_trust(lab: &mut Lab) {
    let c = lab.c.clone();
    let px = lab.px.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 3. X-Forwarded-* trust: never believe the client ====");
    let r = c
        .get(p("/who"))
        .header("x-forwarded-for", "6.6.6.6")
        .header("x-forwarded-proto", "https")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        (
            r["headers"]["x-forwarded-for"].as_str(),
            r["headers"]["x-forwarded-proto"].as_str()
        ),
        (Some("127.0.0.1"), Some("http")),
        "edge proxy: OVERWRITE"
    );
    *px.fwd.lock().unwrap() = Fwd::TrustedProxies(vec!["127.0.0.1".parse().unwrap()]);
    let r = call(
        &c,
        c.get(p("/who"))
            .header("x-forwarded-for", "6.6.6.6, 203.0.113.9")
            .header("x-forwarded-proto", "https"),
        "peer is a TRUSTED proxy: chain is extended, not replaced",
    )
    .await;
    let xff = r.json()["headers"]["x-forwarded-for"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(xff, "6.6.6.6, 203.0.113.9, 127.0.0.1");
    assert_eq!(r.json()["headers"]["x-forwarded-proto"], "https");
    let trusted: Vec<IpAddr> = vec!["127.0.0.1".parse().unwrap(), "203.0.113.9".parse().unwrap()];
    assert_eq!(
        real_client_ip(&xff, &trusted),
        Some("6.6.6.6".parse().unwrap()),
        "203.0.113.9 is our CDN, so the first untrusted hop to its left is the client..."
    );
    assert_eq!(
        real_client_ip(&xff, &["127.0.0.1".parse().unwrap()]),
        Some("203.0.113.9".parse().unwrap()),
        "...while only trusting the nearest proxy stops at 203.0.113.9"
    );
    assert_ne!(
        xff.split(',').next().unwrap(),
        "203.0.113.9",
        "the LEFTMOST entry is attacker-controlled: never use it"
    );
    println!(
        "   backend rule: walk X-Forwarded-For from the right, skipping addresses of proxies you operate."
    );
    *px.fwd.lock().unwrap() = Fwd::Overwrite;
}

/// 4. X-Request-Id: propagated when well-formed, replaced otherwise.
pub(crate) async fn request_ids(lab: &mut Lab) {
    let c = lab.c.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 4. X-Request-Id ====");
    let r = call(
        &c,
        c.get(p("/rid")).header("x-request-id", "trace-abc.123"),
        "well-formed id is propagated",
    )
    .await;
    assert_eq!(
        (
            r.h("x-request-id").as_str(),
            r.json()["headers"]["x-request-id"].as_str()
        ),
        ("trace-abc.123", Some("trace-abc.123"))
    );
    let r = c
        .get(p("/rid"))
        .header("x-request-id", "bad id with spaces")
        .send()
        .await
        .unwrap();
    assert!(
        r.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .starts_with("req-"),
        "malformed id replaced"
    );
    let r = c
        .get(p("/rid"))
        .header("x-request-id", "x".repeat(200))
        .send()
        .await
        .unwrap();
    assert!(
        r.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .starts_with("req-"),
        "oversized id replaced"
    );
}

/// 5. Streaming: bodies are forwarded, not collected.
pub(crate) async fn streaming(lab: &mut Lab) {
    let c = lab.c.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 5. streaming: bodies are forwarded, not collected ====");
    let big = vec![7u8; 2_000_000];
    let r = call(
        &c,
        c.post(p("/upload"))
            .header("content-type", "application/octet-stream")
            .body(reqwest::Body::wrap_stream(futures_util::stream::iter(
                (0..20).map(|_| Ok::<_, std::io::Error>(bytes::Bytes::from(vec![7u8; 100_000]))),
            ))),
        "2 MB chunked upload (no Content-Length => streamed, single attempt)",
    )
    .await;
    assert_eq!(r.json()["body_bytes"], 2_000_000);
    let _ = big;
    let r = call(
        &c,
        c.post(p("/small")).body("hello"),
        "small body: buffered (so a retry could replay it)",
    )
    .await;
    assert_eq!(
        (r.json()["body_bytes"].as_u64(), r.json()["method"].as_str()),
        (Some(5), Some("POST"))
    );
    let st = std::time::Instant::now();
    let r = c.get(p("/stream")).send().await.unwrap();
    let mut s = r.bytes_stream();
    let first = s.next().await.unwrap().unwrap();
    let t_first = st.elapsed();
    let mut all = first.to_vec();
    while let Some(ch) = s.next().await {
        all.extend_from_slice(&ch.unwrap());
    }
    assert_eq!(
        String::from_utf8(all).unwrap(),
        "chunk0;chunk1;chunk2;chunk3;chunk4;"
    );
    assert!(
        t_first < st.elapsed(),
        "first chunk arrived before the stream finished (response streamed through)"
    );
}
