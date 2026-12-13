//! Sections 1 and 2: a strong ETag and `If-None-Match` give 304 with no body, `If-Modified-Since` works on parsed
//! dates, `If-None-Match` wins when both are sent, and each `Cache-Control` directive parses.

use super::world::World;
use crate::cache::parse_cc;
use crate::server::DOC;
use crate::transcript::{send, title};
use crate::validators::{etag_of, parse_http_date};

pub async fn validators(w: &World) {
    let World { srv, c, .. } = w;
    title("1. strong ETag, If-None-Match -> 304 (no body), Last-Modified / If-Modified-Since");
    let etag = etag_of(DOC.as_bytes());
    assert_eq!(etag, etag_of(DOC.as_bytes()), "deterministic");
    assert_ne!(
        etag,
        etag_of(b"another body"),
        "content change => tag change"
    );
    let r = send(c, c.get(srv.url("/doc"))).await;
    assert_eq!((r.status.as_u16(), r.h("etag")), (200, etag.clone()));
    let r = send(c, c.get(srv.url("/doc")).header("if-none-match", &etag)).await;
    assert_eq!(r.status.as_u16(), 304);
    assert!(r.body.is_empty(), "304 has no body");
    assert_eq!(r.h("etag"), etag, "304 repeats the validators");
    let r = send(
        c,
        c.get(srv.url("/doc")).header("if-none-match", "\"nope\""),
    )
    .await;
    assert_eq!(r.status.as_u16(), 200);
    let r = send(
        c,
        c.get(srv.url("/doc"))
            .header("if-modified-since", "Mon, 07 Nov 1994 00:00:00 GMT"),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        304,
        "resource not modified since a later date"
    );
    let r = send(
        c,
        c.get(srv.url("/doc"))
            .header("if-modified-since", "Sat, 05 Nov 1994 00:00:00 GMT"),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        200,
        "resource modified after the given date"
    );
    let r = send(
        c,
        c.get(srv.url("/doc"))
            .header("if-none-match", "\"nope\"")
            .header("if-modified-since", "Mon, 07 Nov 1994 00:00:00 GMT"),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        200,
        "If-None-Match takes precedence over If-Modified-Since"
    );
    assert_eq!(
        parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some(784111777)
    );
}

pub fn cache_control() {
    title("2. Cache-Control directives parsed");
    assert_eq!(parse_cc("public, max-age=3600").max_age, Some(3600));
    assert!(parse_cc("no-cache").no_cache && !parse_cc("no-cache").no_store);
    assert!(parse_cc("no-store").no_store);
    assert!(parse_cc("public, max-age=31536000, immutable").immutable);
    assert!(parse_cc("private, max-age=60").private && !parse_cc("private, max-age=60").public);
    assert!(parse_cc("max-age=30, must-revalidate").must_revalidate);
    println!(
        "no-cache: store, but revalidate every time | no-store: never keep | immutable: never revalidate\n"
    );
}
