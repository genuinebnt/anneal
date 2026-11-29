//! The parsers at their edges, without a network: the hash against its published test value, dates the client
//! controls, a doubled weak prefix, and ranges at the edges (an empty body, a sign, numbers too big to fit).

use crate::server::{Rng, parse_range};
use crate::sha256::{hex, sha256};
use crate::validators::{inm_matches, parse_http_date};

pub fn edge_cases() {
    // SHA-256 of "abc", the published test value: the ETags are only as good as the hash
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    // client-controlled text: bad dates are refused, not computed with
    for bad in [
        "Sun, 06 Nov 9223372036854775807 08:49:37 GMT",
        "Sun, 06 Nov 1994 9223372036854775807:49:37 GMT",
        "Sun, 00 Nov 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 08:49:37:00 GMT",
    ] {
        assert_eq!(parse_http_date(bad), None, "{bad}");
    }
    assert!(
        !inm_matches("W/W/\"x\"", "\"x\""),
        "one weak prefix, not many"
    );
    // ranges at the edges: an empty body, a sign, numbers too big to fit
    let range = |v: String, total| match parse_range(&v, total) {
        Rng::Full => (200, 0, 0),
        Rng::Part(a, b) => (206, a, b),
        Rng::Unsatisfiable => (416, 0, 0),
    };
    assert_eq!(
        range("bytes=-5".into(), 0),
        (416, 0, 0),
        "empty body, no underflow"
    );
    assert_eq!(range("bytes=0-".into(), 0), (416, 0, 0));
    assert_eq!(
        range("bytes=+5-9".into(), 100),
        (200, 0, 0),
        "a sign is not a digit"
    );
    assert_eq!(range("bytes= 5 - 9".into(), 100), (200, 0, 0));
    assert_eq!(
        range("bytes=20000-abc".into(), 100),
        (200, 0, 0),
        "malformed is ignored"
    );
    let huge = "99999999999999999999999";
    assert_eq!(range(format!("bytes=5-{huge}"), 100), (206, 5, 99));
    assert_eq!(range(format!("bytes={huge}-"), 100), (416, 0, 0));
    assert_eq!(range(format!("bytes=-{huge}"), 100), (206, 0, 99));
}
