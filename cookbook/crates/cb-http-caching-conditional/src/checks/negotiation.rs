//! Section 4: one URL, two bodies chosen by `Accept`, so the answer says `Vary: Accept`; 406 for a type it cannot make;
//! gzip on request, which adds `Accept-Encoding` to `Vary`; and a client that decodes gzip gets the same bytes.

use super::world::World;
use crate::transcript::{send, title};

pub async fn negotiation(w: &World) {
    let World { srv, c, .. } = w;
    title("4. Vary + content negotiation + gzip (tower-http CompressionLayer)");
    let j = send(
        c,
        c.get(srv.url("/negotiate"))
            .header("accept", "application/json"),
    )
    .await;
    let t = send(
        c,
        c.get(srv.url("/negotiate")).header("accept", "text/plain"),
    )
    .await;
    assert_eq!(j.h("content-type"), "application/json");
    assert_eq!(t.h("content-type"), "text/plain");
    assert!(
        j.h("vary").to_ascii_lowercase().contains("accept"),
        "same URL, different bodies => Vary: Accept"
    );
    assert_ne!(
        j.body, t.body,
        "a cache keyed by URL alone would serve the wrong variant"
    );
    let n = send(
        c,
        c.get(srv.url("/negotiate")).header("accept", "image/png"),
    )
    .await;
    assert_eq!(n.status.as_u16(), 406);
    let gz = send(
        c,
        c.get(srv.url("/negotiate"))
            .header("accept", "text/plain")
            .header("accept-encoding", "gzip"),
    )
    .await;
    assert_eq!(gz.h("content-encoding"), "gzip");
    assert!(gz.body.starts_with(&[0x1f, 0x8b]), "gzip magic number");
    assert!(
        gz.body.len() < t.body.len() / 5,
        "highly repetitive text compresses well"
    );
    assert!(
        gz.h("vary")
            .to_ascii_lowercase()
            .contains("accept-encoding"),
        "encoding choice is a Vary dimension"
    );
    let auto = reqwest::Client::builder()
        .no_proxy()
        .gzip(true)
        .build()
        .unwrap(); // sends Accept-Encoding, decodes
    let decoded = auto
        .get(srv.url("/negotiate"))
        .header("accept", "text/plain")
        .send()
        .await
        .unwrap();
    assert!(
        decoded.headers().get("content-encoding").is_none(),
        "reqwest strips the header after decoding"
    );
    assert_eq!(
        decoded.bytes().await.unwrap(),
        t.body,
        "decoded gzip body equals the identity body"
    );
    println!(
        "gzip: {} bytes on the wire vs {} identity; decoded body identical\n",
        gz.body.len(),
        t.body.len()
    );
    drop(auto);
}
