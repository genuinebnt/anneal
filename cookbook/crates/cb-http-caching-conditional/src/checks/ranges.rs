//! Sections 5 and 6: single ranges (206), a range past the end (416), multi-range answered whole (200), `If-Range`
//! with a stale tag, `HEAD` and a 304 before any range. Then a download that breaks after every 3500 bytes is
//! resumed with `Range: bytes=N-` and `If-Range`, and its checksum verified.

use super::world::World;
use crate::server::{BLOB_LEN, blob};
use crate::sha256::{hex, sha256};
use crate::transcript::{send, title};
use crate::validators::etag_of;

pub async fn ranges(w: &World) {
    let World { srv, c, .. } = w;
    title("5. Range requests: 206, 416, multi-range, If-Range");
    let full = blob();
    let r = send(c, c.get(srv.url("/blob")).header("range", "bytes=100-199")).await;
    assert_eq!(
        (r.status.as_u16(), r.h("content-range")),
        (206, "bytes 100-199/10000".to_string())
    );
    assert_eq!(r.body, full[100..200]);
    let r = send(c, c.get(srv.url("/blob")).header("range", "bytes=-50")).await;
    assert_eq!(
        (r.status.as_u16(), r.h("content-range")),
        (206, "bytes 9950-9999/10000".to_string())
    );
    let r = send(c, c.get(srv.url("/blob")).header("range", "bytes=9990-")).await;
    assert_eq!(
        (r.h("content-range"), r.body.len()),
        ("bytes 9990-9999/10000".to_string(), 10)
    );
    let r = send(c, c.get(srv.url("/blob")).header("range", "bytes=20000-")).await;
    assert_eq!(
        (r.status.as_u16(), r.h("content-range")),
        (416, "bytes */10000".to_string())
    );
    let r = send(
        c,
        c.get(srv.url("/blob")).header("range", "bytes=0-9,20-29"),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        200,
        "multi-range ignored => full representation (RFC allows)"
    );
    assert_eq!(r.body.len(), BLOB_LEN);
    let r = send(
        c,
        c.get(srv.url("/blob"))
            .header("range", "bytes=0-9")
            .header("if-range", "\"stale-etag\""),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        200,
        "If-Range validator mismatch => whole new representation, not a corrupt splice"
    );
    let r = send(c, c.get(srv.url("/blob"))).await;
    assert_eq!(r.h("accept-ranges"), "bytes");
    let r = send(c, c.head(srv.url("/blob")).header("range", "bytes=0-9")).await;
    assert_eq!(r.status.as_u16(), 200, "Range is ignored for HEAD");
    let r = send(
        c,
        c.get(srv.url("/blob"))
            .header("if-none-match", etag_of(&full))
            .header("range", "bytes=0-9"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 304, "unchanged: no part to send");
}

pub async fn resumable_download(w: &World) {
    let World { state, srv, c } = w;
    let full = blob();
    title(
        "6. resumable download: connection dies mid-body, client reconnects with Range: bytes=N-",
    );
    let (mut buf, mut attempts) = (Vec::<u8>::new(), 0);
    let (mut etag, mut want_sum, mut total) = (String::new(), String::new(), 0usize);
    while attempts < 10 && (buf.is_empty() || buf.len() < total) {
        attempts += 1;
        let mut rb = c.get(srv.url("/flaky"));
        if !buf.is_empty() {
            rb = rb
                .header("range", format!("bytes={}-", buf.len()))
                .header("if-range", &etag);
        }
        let mut resp = rb.send().await.unwrap();
        if buf.is_empty() {
            assert_eq!(resp.status().as_u16(), 200);
            total = resp.content_length().unwrap() as usize;
            etag = resp.headers()["etag"].to_str().unwrap().to_string();
            want_sum = resp.headers()["x-sha256"].to_str().unwrap().to_string();
        } else {
            assert_eq!(resp.status().as_u16(), 206);
            let cr = resp.headers()["content-range"]
                .to_str()
                .unwrap()
                .to_string();
            assert!(
                cr.starts_with(&format!("bytes {}-", buf.len())),
                "server resumed at our offset: {cr}"
            );
        }
        let before = buf.len();
        loop {
            match resp.chunk().await {
                Ok(Some(ch)) => buf.extend_from_slice(&ch),
                Ok(None) => break,
                Err(_) => break, // connection broken mid-body: keep what we have
            }
        }
        println!(
            "attempt {attempts}: {} -> have {} / {total} bytes",
            if before == 0 {
                "GET /flaky".to_string()
            } else {
                format!("GET /flaky Range: bytes={before}-")
            },
            buf.len()
        );
    }
    println!();
    assert_eq!(
        attempts, 3,
        "10000 bytes at 3500 per connection = 3 connections"
    );
    assert_eq!(buf.len(), BLOB_LEN);
    assert_eq!(
        hex(&sha256(&buf)),
        want_sum,
        "final checksum verifies the stitched download"
    );
    assert_eq!(buf, full);
    assert_eq!(state.hits("flaky"), 3);
}
