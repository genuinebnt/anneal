//! [0] The building blocks on their own: the histogram, the parser and its limits, percent decoding, `Range`, and
//! the response writer. No server is started.

use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, UNIX_EPOCH};

use crate::checks::{check, verdict_at_every_cut};
use crate::histogram::{Histogram, LE_US};
use crate::metrics::Metrics;
use crate::parser::{
    HttpError, Limits, MAX_CHUNK_LINE, Parsed, Request, find, parse_request, pct_decode,
    wants_keep_alive,
};
use crate::response::{Response, write_response};
use crate::server::test_cfg;
use crate::static_files::{RangeSpec, http_date, parse_range};

pub fn building_blocks() {
    // ---- 0. unit checks of the building blocks
    println!("\n[0] building blocks");
    let h = Histogram::new();
    for v in 1..=10_000u64 {
        h.record(v);
    }
    let (p50, p99) = (h.quantile(0.5), h.quantile(0.99));
    println!(
        "  histogram of 1..=10000 us: p50={p50} p90={} p99={p99} max={}",
        h.quantile(0.9),
        h.quantile(1.0)
    );
    check(
        "histogram p50 within 12.5% of 5000",
        (4375..=5625).contains(&p50),
    );
    check(
        "histogram p99 within 12.5% of 9900",
        (8660..=11_137).contains(&p99),
    );
    check(
        "http_date(0) and a known timestamp",
        http_date(UNIX_EPOCH) == "Thu, 01 Jan 1970 00:00:00 GMT"
            && http_date(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
                == "Tue, 14 Nov 2023 22:13:20 GMT",
    );
    let lim = test_cfg().limits;
    check(
        "parser: partial request is Incomplete",
        matches!(
            parse_request(b"GET / HTTP/1.1\r\nHost: a\r\n", &lim),
            Parsed::Incomplete { .. }
        ),
    );
    let two = b"GET /a HTTP/1.1\r\nHost: h\r\n\r\nGET /b HTTP/1.1\r\nHost: h\r\n\r\n";
    check(
        "parser: Done reports bytes used (pipelining)",
        matches!(parse_request(two, &lim), Parsed::Done(r, 28) if r.path == "/a"),
    );
    check("parser: Content-Length + chunked is rejected", matches!(parse_request(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n", &lim), Parsed::Bad(HttpError::BadRequest(_))));
    for cut in 0..two.len() {
        // every prefix of a valid request must be Incomplete or Done, never Bad and never a panic
        assert!(
            !matches!(parse_request(&two[..cut], &lim), Parsed::Bad(_)),
            "prefix {cut}"
        );
    }
    check("parser: no valid prefix is ever 'Bad'", true);

    let request_line = |n: usize| {
        let target = "a".repeat(n - "GET / HTTP/1.1".len());
        format!("GET /{target} HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()
    };
    let max = lim.max_request_line;
    check(
        "request-line limit does not depend on where the bytes are cut",
        verdict_at_every_cut(&request_line(max), &lim) == Some(200)
            && verdict_at_every_cut(&request_line(max + 1), &lim) == Some(414),
    );
    const CHUNKED: &str = "POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n";
    let chunk_line =
        |n: usize| format!("{CHUNKED}1;{}\r\nz\r\n0\r\n\r\n", "e".repeat(n - 2)).into_bytes();
    check(
        "chunk-line limit does not depend on where the bytes are cut",
        verdict_at_every_cut(&chunk_line(MAX_CHUNK_LINE), &lim) == Some(200)
            && verdict_at_every_cut(&chunk_line(MAX_CHUNK_LINE + 1), &lim) == Some(400),
    );
    let small = Limits {
        max_header_bytes: 128,
        ..lim.clone()
    };
    // `n` bytes of trailer section: one trailer line, then the empty line
    let trailers = |n: usize| {
        format!(
            "{CHUNKED}0\r\nT: {}\r\n\r\n",
            "t".repeat(n - "T: \r\n\r\n".len())
        )
        .into_bytes()
    };
    let many_trailers = format!("{CHUNKED}0\r\n{}", "T: x\r\n".repeat(100)).into_bytes();
    let endless_trailer = format!("{CHUNKED}0\r\n{}", "t".repeat(1000)).into_bytes();
    check(
        "the trailer section is bounded, finished or not",
        verdict_at_every_cut(&trailers(128), &small) == Some(200)
            && verdict_at_every_cut(&trailers(129), &small) == Some(431)
            && verdict_at_every_cut(&many_trailers, &small) == Some(431)
            && verdict_at_every_cut(&endless_trailer, &small) == Some(431),
    );
    for second in ["gzip", "chunked", "identity"] {
        let raw = format!(
            "POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: {second}\r\n\r\n0\r\n\r\n"
        );
        assert!(
            matches!(
                parse_request(raw.as_bytes(), &lim),
                Parsed::Bad(HttpError::BadRequest(_))
            ),
            "second Transfer-Encoding: {second}"
        );
    }
    check("parser: a repeated Transfer-Encoding is rejected", true);
    check(
        "percent decoding takes exactly two hex digits",
        pct_decode("%2e%2E%41").as_deref() == Some("..A")
            && ["a%+5", "%-0", "% 5", "%4", "%", "%g0", "%ff"]
                .iter()
                .all(|bad| pct_decode(bad).is_none()),
    );
    let m = Metrics::new();
    for le in LE_US {
        m.latency.record(le);
        m.latency.record(le + 1);
    }
    let report = m.render();
    check(
        "Prometheus le buckets include a sample equal to the bound, and not the next value",
        LE_US.iter().enumerate().all(|(i, le)| {
            let line = format!(
                "http_request_duration_us_bucket{{le=\"{le}\"}} {}\n",
                2 * i + 1
            );
            report.contains(&line)
        }),
    );
    let covered = (0..64)
        .flat_map(|e| [(1u64 << e) - 1, 1 << e, (1 << e) + 1])
        .chain([u64::MAX])
        .all(|v| {
            let top = Histogram::upper(Histogram::index(v));
            top >= v && top - v <= v / 8
        });
    let huge = Histogram::new();
    huge.record(1 << 50);
    huge.record(u64::MAX);
    check(
        "histogram covers all of u64 within 12.5%",
        covered && ((1u64 << 50)..=(9 << 47)).contains(&huge.quantile(0.5)),
    );

    let refused: [(&str, &str); 7] = [
        (
            "a bare LF in a header value",
            "GET / HTTP/1.1\r\nHost: h\r\nX: a\nContent-Length: 9\r\n\r\n",
        ),
        (
            "a bare LF in the target",
            "GET /a\nb HTTP/1.1\r\nHost: h\r\n\r\n",
        ),
        (
            "a no-break space after chunked",
            "POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\u{a0}\r\n\r\n0\r\n\r\n",
        ),
        (
            "two Host headers",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
        ),
        (
            "Transfer-Encoding on HTTP/1.0",
            "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ),
        (
            "a bare LF in a chunk extension",
            "POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n1;a\nb\r\nz\r\n0\r\n\r\n",
        ),
        (
            "a bare LF in a trailer",
            "POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nT: a\nb\r\n\r\n",
        ),
    ];
    for (what, raw) in refused {
        check(
            &format!("parser refuses {what}"),
            matches!(
                parse_request(raw.as_bytes(), &lim),
                Parsed::Bad(HttpError::BadRequest(_))
            ),
        );
    }
    check(
        "no 100 Continue is asked for on HTTP/1.0",
        matches!(
            parse_request(
                b"POST / HTTP/1.0\r\nContent-Length: 1\r\nExpect: 100-continue\r\n\r\n",
                &lim
            ),
            Parsed::Incomplete {
                expect_continue: false
            }
        ),
    );
    let two_headers = Request {
        minor: 1,
        headers: ["keep-alive", "close"]
            .map(|v| ("connection".to_string(), v.to_string()))
            .to_vec(),
        ..Default::default()
    };
    check(
        "`close` in a second Connection header counts",
        !wants_keep_alive(&two_headers),
    );
    check(
        "Range takes digits only, and a huge number is merely large",
        matches!(parse_range("bytes=+0-+5", 10), RangeSpec::Ignore)
            && matches!(parse_range("bytes=-+5", 10), RangeSpec::Ignore)
            && matches!(
                parse_range("bytes=0-99999999999999999999999", 10),
                RangeSpec::Bytes(0, 9)
            )
            && matches!(
                parse_range("bytes=99999999999999999999999-", 10),
                RangeSpec::Unsatisfiable
            ),
    );
    let mut wire = Vec::new();
    let stray = Response::new(304).body_stream([b"x".to_vec()].into_iter());
    write_response(&mut wire, stray, false, true, 1).expect("write into a Vec");
    check(
        "a 304 sends no body and no framing header, even if given a stream",
        wire.ends_with(b"Connection: keep-alive\r\n\r\n")
            && find(&wire, b"Transfer-Encoding").is_none(),
    );
    let mut wire = Vec::new();
    let injected = Response::new(200).header("X-Note", "a\r\nSet-Cookie: stolen=1");
    check(
        "a header holding CR or LF is not written",
        write_response(&mut wire, injected, false, true, 1).is_err() && wire.is_empty(),
    );
    let full = Histogram::new();
    full.record(u64::MAX);
    full.record(5);
    check(
        "the histogram sum saturates",
        full.sum.load(SeqCst) == u64::MAX,
    );

    for name in [
        "Content-Length\u{a0}",
        "Content-Length\u{2003}",
        "Transfer(Encoding)",
        "X Y",
        "X\"Y\"",
    ] {
        let raw = format!("POST / HTTP/1.1\r\nHost: h\r\n{name}: 3\r\n\r\nabc");
        assert!(
            matches!(
                parse_request(raw.as_bytes(), &lim),
                Parsed::Bad(HttpError::BadRequest(_))
            ),
            "header name {name:?}"
        );
    }
    check("parser refuses a header name that is not a token", true);
    // `last` is the length of the last size line; four full lines of 40 bytes come before it
    let padded = |last: usize| {
        let chunk = |n: usize| format!("1;{}\r\nz\r\n", "e".repeat(n - 2));
        format!("{CHUNKED}{}{}0\r\n\r\n", chunk(40).repeat(4), chunk(last)).into_bytes()
    };
    let tight = Limits {
        max_body: 100,
        max_header_bytes: 128,
        ..lim.clone()
    };
    check(
        "the encoded chunked body is capped at max_body + max_header_bytes, wherever it is cut",
        verdict_at_every_cut(&padded(38), &tight) == Some(200)
            && verdict_at_every_cut(&padded(39), &tight) == Some(413),
    );
    // one byte of body for every 45 sent: the body limit alone would let this buffer almost 3 MB
    let mut flood = CHUNKED.as_bytes().to_vec();
    for _ in 0..2000 {
        flood.extend_from_slice(format!("1;{}\r\nz\r\n", "e".repeat(38)).as_bytes());
    }
    let cap = lim.max_body + lim.max_header_bytes;
    check(
        "an unfinished flood of padded chunks is refused once it fills the cap",
        matches!(
            parse_request(&flood[..CHUNKED.len() + cap], &lim),
            Parsed::Bad(HttpError::BodyTooLarge)
        ),
    );
}
