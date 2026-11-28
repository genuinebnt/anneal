//! The public API as a reader would use it: the incremental request parser and the latency histogram, the two parts
//! that work without a server.

use mini_http_server_thread_pool::{Histogram, HttpError, Limits, Parsed, parse_request};

fn limits() -> Limits {
    Limits {
        max_request_line: 2048,
        max_header_bytes: 8192,
        max_headers: 64,
        max_body: 64 * 1024,
    }
}

#[test]
fn feed_the_parser_as_bytes_arrive() {
    let raw = b"POST /upload?tag=a HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nhello";
    let mut buf = Vec::new();
    let mut answer = None;
    for &b in raw {
        buf.push(b); // one byte per read: the worst a network can do
        match parse_request(&buf, &limits()) {
            Parsed::Incomplete { .. } => {}
            Parsed::Done(req, used) => answer = Some((req, used)),
            Parsed::Bad(e) => panic!("a valid prefix was refused: {e:?}"),
        }
    }
    let (req, used) = answer.expect("the whole request arrived");
    assert_eq!(used, raw.len());
    assert_eq!(
        (req.method.as_str(), req.path.as_str(), req.query.as_str()),
        ("POST", "/upload", "tag=a")
    );
    assert_eq!(
        req.header("content-length"),
        Some("5"),
        "header names are lower-cased"
    );
    assert_eq!(req.body, b"hello");
}

#[test]
fn a_request_smuggling_attempt_is_a_400() {
    let raw = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
    let Parsed::Bad(e) = parse_request(raw, &limits()) else {
        panic!("both framings at once must be refused")
    };
    assert!(matches!(e, HttpError::BadRequest(_)));
    assert_eq!(e.status(), 400);
}

#[test]
fn a_chunked_body_is_reassembled() {
    let raw = b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;ext=1\r\nde\r\n0\r\n\r\n";
    let Parsed::Done(req, _) = parse_request(raw, &limits()) else {
        panic!("a whole chunked request")
    };
    assert_eq!(req.body, b"abcde");
}

#[test]
fn the_histogram_answers_quantiles_within_an_eighth() {
    let h = Histogram::default();
    for v in 1..=1000 {
        h.record(v);
    }
    assert_eq!(h.count(), 1000);
    let p90 = h.quantile(0.9);
    assert!((900..=1013).contains(&p90), "p90 = {p90}");
}
