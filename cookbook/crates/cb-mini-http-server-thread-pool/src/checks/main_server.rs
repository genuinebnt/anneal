//! [1] to [7]: one server with 8 workers, and a few clients that stay connected across the sections. Routes and
//! middleware, pipelining, request bodies, protocol errors, static files, streaming, and the metrics that all of
//! those requests left behind. So the sections run in this order, on the same server.

use std::io::Read;

use crate::app::{Ctl, build_app};
use crate::checks::Fixture;
use crate::checks::{check, check_no_smuggling};
use crate::client::{Client, Resp};
use crate::metrics::metric_value;
use crate::server::{Server, test_cfg};

/// Runs [1] to [7] in order on one server with 8 workers. The clients `c` (sections 1 and 3 to 7) and `p` (section 2)
/// stay connected throughout, and section 7 reads the metrics that all of them left behind. So does `old`, the
/// HTTP/1.0 client of section 6: the server closed its side, but it stays open, so the server is still in its
/// lingering close and counts it as active.
pub fn main_server(fx: &Fixture) {
    let srv = Server::start(test_cfg(), build_app(&fx.public, fx.ctl.clone())).expect("start");
    let mut c = Client::connect(srv.addr);
    routes(&mut c, &fx.ctl);
    let p = pipelining(&srv);
    bodies(&mut c);
    errors(&srv);
    static_files(&srv, &mut c);
    let old = streaming(&srv, &mut c);
    metrics_and_shutdown(srv, c, p);
    drop(old);
}

fn routes(c: &mut Client, ctl: &Ctl) {
    // ---- 1. routes, middleware, HEAD
    println!("\n[1] routes and middleware (8 workers, queue 16)");
    let r = c.get("/hello");
    println!(
        "  GET /hello -> {} {:?} X-Request-Id={:?} Server-Timing={:?}",
        r.status,
        r.text(),
        r.header("x-request-id"),
        r.header("server-timing")
    );
    check("GET /hello", r.status == 200 && r.text() == "hello");
    check(
        "request-id generated",
        r.header("x-request-id")
            .is_some_and(|v| v.starts_with("req-")),
    );
    check(
        "timing middleware adds Server-Timing",
        r.header("server-timing")
            .is_some_and(|v| v.starts_with("app;dur=")),
    );
    let r = c.request("GET", "/echo/xyz", &[("X-Request-Id", "abc-123")], b"");
    check(
        "request-id echoed when the client sent a sane one",
        r.header("x-request-id") == Some("abc-123") && r.text() == "echo:xyz",
    );
    let r = c.get("/users/7/posts/42");
    println!("  GET /users/7/posts/42 -> {:?}", r.text());
    check("path parameters", r.text() == "user=7 post=42");
    check("404 for unknown path", c.get("/nope").status == 404);
    let r = c.request("POST", "/hello", &[], b"x");
    println!(
        "  POST /hello -> {} Allow={:?}",
        r.status,
        r.header("allow")
    );
    check(
        "405 with Allow",
        r.status == 405 && r.header("allow") == Some("GET"),
    );
    let r = c.request("HEAD", "/hello", &[], b"");
    check(
        "HEAD: same headers, Content-Length 5, no body",
        r.status == 200 && r.header("content-length") == Some("5") && r.body.is_empty(),
    );
    check(
        "connection still in sync after HEAD (no stray body bytes)",
        c.get("/echo/after-head").text() == "echo:after-head",
    );
    println!(
        "  recent log lines: {:?}",
        ctl.log
            .lock()
            .unwrap()
            .iter()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
    );
}

fn pipelining(srv: &Server) -> Client {
    // ---- 2. pipelining and incremental parsing
    println!("\n[2] pipelining and byte-at-a-time requests");
    let mut p = Client::connect(srv.addr);
    let burst = "GET /echo/one HTTP/1.1\r\nHost: t\r\n\r\nGET /echo/two HTTP/1.1\r\nHost: t\r\n\r\nHEAD /hello HTTP/1.1\r\nHost: t\r\n\r\n\
                 POST /upload HTTP/1.1\r\nHost: t\r\nContent-Length: 5\r\n\r\nhelloGET /echo/five HTTP/1.1\r\nHost: t\r\n\r\n";
    p.send(burst.as_bytes()); // five requests, ONE write
    let got: Vec<Resp> = [false, false, true, false, false]
        .iter()
        .map(|&h| p.read_response(h).expect("pipelined response"))
        .collect();
    println!(
        "  5 requests in one write -> {:?}",
        got.iter().map(|r| (r.status, r.text())).collect::<Vec<_>>()
    );
    check(
        "pipelined responses arrive in request order",
        got[0].text() == "echo:one"
            && got[1].text() == "echo:two"
            && got[2].body.is_empty()
            && got[3].text() == "received 5 bytes"
            && got[4].text() == "echo:five",
    );
    let slow_req = b"GET /echo/dribble HTTP/1.1\r\nHost: t\r\nX-Pad: 0123456789\r\n\r\n";
    for b in slow_req.iter() {
        p.send(&[*b]); // TCP_NODELAY on both sides: nearly one segment per byte
    }
    check(
        "request delivered one byte per write is parsed",
        p.read_response(false).unwrap().text() == "echo:dribble",
    );
    p
}

fn bodies(c: &mut Client) {
    // ---- 3. bodies: content-length, chunked, 100-continue
    println!("\n[3] request bodies");
    let r = c.request("POST", "/echo-body", &[], b"plain body");
    check(
        "Content-Length body echoed",
        r.body == b"plain body" && r.header("x-body-len") == Some("10"),
    );
    c.send(b"POST /echo-body HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n");
    c.send(b"5\r\nhello\r\n");
    c.send(b"6;ext=1\r\n world\r\n");
    c.send(b"0\r\nTrailer: x\r\n\r\n");
    let r = c.read_response(false).unwrap();
    println!("  chunked upload (3 writes) -> {:?}", r.text());
    check(
        "chunked request body reassembled (with extension and trailer)",
        r.text() == "hello world",
    );
    c.send(
        b"POST /upload HTTP/1.1\r\nHost: t\r\nContent-Length: 11\r\nExpect: 100-continue\r\n\r\n",
    );
    let interim = c.read_response(false).unwrap();
    println!("  Expect: 100-continue -> interim {}", interim.status);
    check(
        "server sent 100 Continue before the body",
        interim.status == 100,
    );
    c.send(b"hello world");
    check(
        "final response after the body",
        c.read_response(false).unwrap().text() == "received 11 bytes",
    );
}

fn errors(srv: &Server) {
    // ---- 4. protocol errors
    println!("\n[4] limits and errors (each closes the connection)");
    let cases: Vec<(&str, Vec<u8>, u16)> = vec![
        ("garbage request line", b"BOGUS\r\n\r\n".to_vec(), 400),
        ("URI of 3000 bytes", format!("GET /{} HTTP/1.1\r\nHost: t\r\n\r\n", "a".repeat(3000)).into_bytes(), 414),
        ("one 9000-byte header", format!("GET / HTTP/1.1\r\nHost: t\r\nX-Big: {}\r\n\r\n", "b".repeat(9000)).into_bytes(), 431),
        ("100 headers", format!("GET / HTTP/1.1\r\nHost: t\r\n{}\r\n", (0..100).map(|i| format!("X-{i}: v\r\n")).collect::<String>()).into_bytes(), 431),
        ("Content-Length 10 MB (answered before any body)", b"POST /upload HTTP/1.1\r\nHost: t\r\nContent-Length: 10000000\r\n\r\n".to_vec(), 413),
        ("chunk bigger than the limit", b"POST /upload HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFF\r\n".to_vec(), 413),
        ("smuggling attempt: CL + TE", b"POST /upload HTTP/1.1\r\nHost: t\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n".to_vec(), 400),
        ("HTTP/1.1 without Host", b"GET / HTTP/1.1\r\n\r\n".to_vec(), 400),
    ];
    for (name, bytes, want) in cases {
        let mut e = Client::connect(srv.addr);
        e.send(&bytes);
        let r = e.read_response(false).unwrap();
        println!("  {name:<52} -> {}", r.status);
        check(
            &format!("{name}: {want} and connection closed"),
            r.status == want && r.header("connection") == Some("close") && e.closed_by_peer(),
        );
    }

    check_no_smuggling("thread pool", srv.addr);
}

fn static_files(srv: &Server, c: &mut Client) {
    // ---- 5. static files
    println!("\n[5] static files: ETag, Last-Modified, Range, traversal");
    let r = c.get("/static/index.txt");
    let etag = r.header("etag").unwrap().to_string();
    println!(
        "  GET /static/index.txt -> {} ETag={etag} Last-Modified={:?}",
        r.status,
        r.header("last-modified")
    );
    check(
        "static 200 with validators",
        r.status == 200
            && r.text() == "hello from a static file\n"
            && r.header("last-modified")
                .is_some_and(|d| d.ends_with("GMT")),
    );
    let r2 = c.request("GET", "/static/index.txt", &[("If-None-Match", &etag)], b"");
    check(
        "If-None-Match -> 304 with no body",
        r2.status == 304 && r2.body.is_empty(),
    );
    let r3 = c.request(
        "GET",
        "/static/index.txt",
        &[("If-None-Match", "\"stale\"")],
        b"",
    );
    check(
        "stale ETag -> full 200",
        r3.status == 200 && !r3.body.is_empty(),
    );
    let lm = r.header("last-modified").unwrap().to_string();
    check(
        "If-Modified-Since -> 304",
        c.request(
            "GET",
            "/static/index.txt",
            &[("If-Modified-Since", &lm)],
            b"",
        )
        .status
            == 304,
    );
    let big: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    let r = c.request("GET", "/static/big.bin", &[("Range", "bytes=0-9")], b"");
    println!(
        "  Range bytes=0-9 -> {} Content-Range={:?}",
        r.status,
        r.header("content-range")
    );
    check(
        "206 first ten bytes",
        r.status == 206
            && r.body == big[0..10]
            && r.header("content-range") == Some("bytes 0-9/1000"),
    );
    let r = c.request("GET", "/static/big.bin", &[("Range", "bytes=990-")], b"");
    check(
        "206 open-ended range",
        r.status == 206
            && r.body == big[990..]
            && r.header("content-range") == Some("bytes 990-999/1000"),
    );
    let r = c.request("GET", "/static/big.bin", &[("Range", "bytes=-10")], b"");
    check("206 suffix range", r.status == 206 && r.body == big[990..]);
    let r = c.request(
        "GET",
        "/static/big.bin",
        &[("Range", "bytes=500-5000")],
        b"",
    );
    check(
        "206 end clamped to file size",
        r.status == 206
            && r.body == big[500..]
            && r.header("content-range") == Some("bytes 500-999/1000"),
    );
    let r = c.request(
        "GET",
        "/static/big.bin",
        &[("Range", "bytes=2000-3000")],
        b"",
    );
    println!(
        "  Range bytes=2000-3000 -> {} Content-Range={:?}",
        r.status,
        r.header("content-range")
    );
    check(
        "416 with Content-Range: bytes */1000",
        r.status == 416 && r.header("content-range") == Some("bytes */1000"),
    );
    for range in ["bytes=0-9", "bytes=2000-3000"] {
        let r = c.request("HEAD", "/static/big.bin", &[("Range", range)], b"");
        check(
            &format!("HEAD ignores Range: {range}"),
            r.status == 200
                && r.header("content-length") == Some("1000")
                && r.header("content-range").is_none(),
        );
    }
    check(
        "full file without Range",
        c.get("/static/big.bin").body == big,
    );
    check(
        "nested file",
        c.get("/static/sub/nested.txt").text() == "nested\n",
    );
    check(
        "missing file 404",
        c.get("/static/missing.txt").status == 404,
    );
    for evil in [
        "/static/../secret.txt",
        "/static/sub/../../secret.txt",
        "/static/%2e%2e/secret.txt",
        "/static/..%2fsecret.txt",
        "/static/%2e%2e%2f%2e%2e%2fetc/passwd",
        "/static/sub%5c..%5c..%5csecret.txt",
        "/static/escape.txt",
    ] {
        let mut e = Client::connect(srv.addr);
        let r = e.get(evil);
        println!("  {evil:<44} -> {}", r.status);
        check(
            &format!("traversal blocked: {evil}"),
            (r.status == 403 || r.status == 404) && !r.text().contains("SECRET"),
        );
    }
    check(
        "symlink escaping the root is 403",
        Client::connect(srv.addr).get("/static/escape.txt").status == 403,
    );
}

fn streaming(srv: &Server, c: &mut Client) -> Client {
    // ---- 6. streaming
    println!("\n[6] streaming chunked response");
    let r = c.get("/stream/5");
    println!(
        "  GET /stream/5 -> {} Transfer-Encoding={:?} body={:?}",
        r.status,
        r.header("transfer-encoding"),
        r.text()
    );
    check(
        "chunked response decoded",
        r.header("transfer-encoding") == Some("chunked")
            && r.header("content-length").is_none()
            && r.text() == "line 0\nline 1\nline 2\nline 3\nline 4\n",
    );
    check(
        "connection reusable after a chunked response",
        c.get("/hello").text() == "hello",
    );
    let mut old = Client::connect(srv.addr);
    old.send(b"GET /stream/3 HTTP/1.0\r\nConnection: keep-alive\r\n\r\n");
    let mut raw = Vec::new();
    let ended = old.s.read_to_end(&mut raw).is_ok();
    let raw = String::from_utf8_lossy(&raw);
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or_default();
    check(
        "HTTP/1.0 stream: no chunked coding, the body ends when the connection closes",
        ended
            && !head.contains("Transfer-Encoding")
            && head.contains("Connection: close")
            && body == "line 0\nline 1\nline 2\n",
    );
    old
}

fn metrics_and_shutdown(srv: Server, mut c: Client, p: Client) {
    // ---- 7. metrics
    println!("\n[7] /metrics (Prometheus text format)");
    let r = c.get("/metrics");
    let text = r.text();
    for l in text.lines().filter(|l| !l.starts_with('#')).take(12) {
        println!("  {l}");
    }
    check(
        "metrics expose counters, gauges and histogram",
        text.contains("# TYPE http_requests_total counter")
            && text.contains("http_request_duration_us_bucket{le=\"+Inf\"}")
            && metric_value(&text, "http_requests_total").unwrap() > 20,
    );
    check(
        "active connections gauge sees our open connections",
        metric_value(&text, "http_connections_active").unwrap() >= 2,
    );
    drop((c, p));
    let rep = srv.shutdown();
    println!(
        "  main server shut down: joined {} workers in {:?}, threads still running: {}",
        rep.workers_joined, rep.elapsed, rep.live_threads
    );
    check(
        "shutdown leaves no thread running",
        rep.live_threads == 0 && rep.workers_joined == 8,
    );
}
