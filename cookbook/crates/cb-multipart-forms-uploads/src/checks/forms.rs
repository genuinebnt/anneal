//! Section 1: `application/x-www-form-urlencoded` through the hand-written parser and through axum's `Form`, with the
//! same answer; three malformed bodies refused with 400; an encode/decode round trip; and the route's body limit.

use serde_json::json;

use super::world::World;
use crate::transcript::call;
use crate::urlencoded::{parse_urlencoded, pct_encode_form};

pub async fn urlencoded_forms(w: &World) {
    let c = &w.c;
    let url = |p: &str| w.url(p);
    println!("==== 1. application/x-www-form-urlencoded ====");
    let body = "name=Ada+Lovelace&note=100%25+sure&tag=a&tag=b&city=caf%C3%A9&empty=&flag";
    let r = call(
        c,
        c.post(url("/form"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body),
        "own parser: + => space, %XX decoded, repeated keys grouped",
    )
    .await;
    let j = r.json();
    assert_eq!(
        (
            j["name"][0].as_str(),
            j["note"][0].as_str(),
            j["city"][0].as_str()
        ),
        (Some("Ada Lovelace"), Some("100% sure"), Some("café"))
    );
    assert_eq!(j["tag"], json!(["a", "b"]));
    assert_eq!(
        (j["empty"][0].as_str(), j["flag"][0].as_str()),
        (Some(""), Some(""))
    );
    let r2 = call(
        c,
        c.post(url("/form-axum"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body),
        "axum's Form extractor gives the same answer",
    )
    .await;
    assert_eq!(r2.json(), j);
    for (bad, why) in [
        ("a=%zz", "bad hex"),
        ("a=%", "truncated escape"),
        ("a=%C3%28", "invalid UTF-8"),
    ] {
        let r = call(
            c,
            c.post(url("/form"))
                .header("content-type", "application/x-www-form-urlencoded")
                .body(bad),
            &format!("malformed input ({why}) => 400"),
        )
        .await;
        assert_eq!(r.status, 400);
    }
    assert_eq!(
        parse_urlencoded(&format!("k={}", pct_encode_form("a b&c=d/é"))).unwrap(),
        vec![("k".to_string(), "a b&c=d/é".to_string())],
        "encode/decode roundtrip"
    );
    let r = call(
        c,
        c.post(url("/form"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("x={}", "a".repeat(10_000))),
        "body limit on the form route (4 KiB) => 413",
    )
    .await;
    assert_eq!(r.status, 413);
}
