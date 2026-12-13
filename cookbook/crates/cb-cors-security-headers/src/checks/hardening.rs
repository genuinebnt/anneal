//! The hardened server: the five security headers on a 200 and a 404, the body limit with and without a
//! `Content-Length`, 408 against 504, and a client that honours `Retry-After` in both of its forms.

use std::sync::atomic::Ordering;

use super::World;
use crate::app::T0;
use crate::hardening::{fmt_http_date, parse_retry_after};
use crate::transcript::{send, title};

pub async fn hardening(w: &World) {
    let (hard, app, c) = (&w.hard, &w.app, &w.c);
    title("security headers on every response (200, 404, 413)");
    let want = [
        (
            "strict-transport-security",
            "max-age=63072000; includeSubDomains",
        ),
        ("x-content-type-options", "nosniff"),
        (
            "content-security-policy",
            "default-src 'self'; frame-ancestors 'none'",
        ),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        ("x-frame-options", "DENY"),
    ];
    let r = send(c, c.get(hard.url("/ok"))).await;
    let nf = send(c, c.get(hard.url("/missing"))).await;
    for e in [&r, &nf] {
        for (k, v) in want {
            assert_eq!(e.h(k), v, "{k} on {}", e.status);
        }
    }
    assert_eq!(nf.status.as_u16(), 404);
    println!(
        "(HSTS is only honoured by browsers over HTTPS; CSP frame-ancestors supersedes X-Frame-Options in modern browsers)\n"
    );

    title("request body limit (1024 bytes): 413 Payload Too Large");
    let r = send(c, c.post(hard.url("/echo")).body("x".repeat(512))).await;
    assert_eq!(
        (r.status.as_u16(), r.text()),
        (200, "got 512 bytes".to_string())
    );
    let r = send(c, c.post(hard.url("/echo")).body("x".repeat(4096))).await;
    assert_eq!(
        r.status.as_u16(),
        413,
        "declared Content-Length over the limit: rejected before reading"
    );
    assert_eq!(
        r.h("x-frame-options"),
        "DENY",
        "security headers also decorate the 413"
    );
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> =
        (0..6).map(|_| Ok(vec![b'y'; 512])).collect();
    let r = c
        .post(hard.url("/echo"))
        .body(reqwest::Body::wrap_stream(futures_util::stream::iter(
            chunks,
        )))
        .send()
        .await
        .unwrap();
    println!(
        "streamed 3072-byte chunked upload (no Content-Length) -> {}\n",
        r.status()
    );
    assert_eq!(
        r.status().as_u16(),
        413,
        "no Content-Length: the limit is enforced while reading"
    );

    title("request timeouts: 408 Request Timeout vs 504 Gateway Timeout");
    // the handler sleeps 30 s and the client waits 5 s, so only a timeout layer that works can answer
    let r = send(c, c.get(hard.url("/slow-408"))).await;
    assert_eq!(r.status.as_u16(), 408);
    let r = send(c, c.get(hard.url("/slow-504"))).await;
    assert_eq!(r.status.as_u16(), 504);
    println!(
        "408 = the server gave up waiting; 504 = a gateway/upstream gave up. Pick the one that tells the client who is at fault.\n"
    );

    title("Retry-After on 429 and 503");
    for i in 1..=3 {
        assert_eq!(
            c.get(hard.url("/limited")).send().await.unwrap().status(),
            200,
            "request {i}"
        );
    }
    app.now.fetch_add(4, Ordering::SeqCst);
    let r = send(c, c.get(hard.url("/limited"))).await;
    assert_eq!(r.status.as_u16(), 429);
    assert_eq!(r.h("retry-after"), "6", "10s window, 4s elapsed");
    let wait = parse_retry_after(&r.h("retry-after"), T0 + 4).unwrap();
    app.now.fetch_add(wait, Ordering::SeqCst); // a polite client sleeps `wait` seconds (virtual clock here)
    assert_eq!(
        c.get(hard.url("/limited")).send().await.unwrap().status(),
        200,
        "after honouring Retry-After the window reset"
    );
    let m = send(c, c.get(hard.url("/maintenance"))).await;
    assert_eq!(m.status.as_u16(), 503);
    let date = m.h("retry-after");
    assert!(date.ends_with("GMT"), "HTTP-date form: {date}");
    assert_eq!(
        parse_retry_after(&date, T0 + 10),
        Some(120),
        "HTTP-date (now+120s) converted to a delay of 120s"
    );
    assert_eq!(parse_retry_after("120", T0), Some(120));
    assert_eq!(fmt_http_date(784111777), "Sun, 06 Nov 1994 08:49:37 GMT");
}
