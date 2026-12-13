use solution::*;

/// The same rules written for clarity, allowed to allocate: what the tests compare against.
#[allow(dead_code)]
fn reference(line: &str) -> String {
    let parts: Vec<&str> = line.split(' ').collect();
    if parts.len() != 3 || !parts[2].starts_with("HTTP/") {
        return "400 bad request\n".to_string();
    }
    let method = parts[0].to_ascii_uppercase();
    if method != "GET" && method != "POST" {
        return format!("405 {method}\n");
    }
    let (path, query) = parts[1].split_once('?').unwrap_or((parts[1], ""));
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["users", id] if id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u64>().is_ok() => {
            format!(
                "200 users {} {}\n",
                id.parse::<u64>().unwrap(),
                if query.is_empty() { "-" } else { query }
            )
        }
        ["health"] => "200 health\n".to_string(),
        _ => format!("404 {path}\n"),
    }
}

/// Runs `handle` with room in `out` and returns what it wrote and how many allocations it made.
#[allow(dead_code)]
fn run(line: &str) -> (String, u64) {
    let mut out = String::with_capacity(256);
    let (_, n) = anneal_prelude::allocs(|| handle(line, &mut out));
    (out, n.count)
}

#[test]
fn leading_zeros_are_dropped() {
    check!(
        r#"GET /users/007 HTTP/1.1"#,
        run("GET /users/007 HTTP/1.1"),
        ("200 users 7 -\n".to_string(), 0)
    );
}

#[test]
fn a_plus_sign_is_not_a_digit() {
    check!(
        r#"GET /users/+5 HTTP/1.1"#,
        run("GET /users/+5 HTTP/1.1"),
        ("404 /users/+5\n".to_string(), 0)
    );
}

#[test]
fn an_id_over_u64_is_not_found() {
    check!(
        r#"GET /users/18446744073709551616 HTTP/1.1"#,
        run("GET /users/18446744073709551616 HTTP/1.1").0,
        "404 /users/18446744073709551616\n"
    );
}

#[test]
fn u64_max_is_found() {
    check!(
        r#"GET /users/18446744073709551615 HTTP/1.1"#,
        run("GET /users/18446744073709551615 HTTP/1.1"),
        ("200 users 18446744073709551615 -\n".to_string(), 0)
    );
}

#[test]
fn empty_line() {
    check!(
        r#"the empty line"#,
        run(""),
        ("400 bad request\n".to_string(), 0)
    );
}

#[test]
fn double_space_is_four_parts() {
    check!(
        r#"GET  /health HTTP/1.1"#,
        run("GET  /health HTTP/1.1"),
        ("400 bad request\n".to_string(), 0)
    );
}

#[test]
fn version_must_start_with_http() {
    check!(
        r#"GET /health HTTPS/1"#,
        run("GET /health HTTPS/1"),
        ("400 bad request\n".to_string(), 0)
    );
}

#[test]
fn repeated_slashes_are_skipped() {
    check!(
        r#"GET //users//9 HTTP/1.1"#,
        run("GET //users//9 HTTP/1.1"),
        ("200 users 9 -\n".to_string(), 0)
    );
}

#[test]
fn extra_segment_is_not_found() {
    check!(
        r#"GET /users/1/2 HTTP/1.1"#,
        run("GET /users/1/2 HTTP/1.1"),
        ("404 /users/1/2\n".to_string(), 0)
    );
}

#[test]
fn root_is_not_found() {
    check!(
        r#"GET / HTTP/1.1"#,
        run("GET / HTTP/1.1"),
        ("404 /\n".to_string(), 0)
    );
}

#[test]
fn output_is_appended() {
    let mut out = String::with_capacity(256);
    out.push_str("x\n");
    handle("GET /health HTTP/1.1", &mut out);
    check!(r#"out already holds "x\n""#, out, "x\n200 health\n");
}

#[test]
fn random_requests_match_the_reference_and_never_allocate() {
    let mut rng = anneal_prelude::Rng::new(7303);
    let methods = ["GET", "get", "Post", "POST", "PUT", "delete", "", "G"];
    let targets = [
        "/users/42",
        "/users/007?verbose=1",
        "/users/",
        "/users/4x",
        "/users/18446744073709551616",
        "/health",
        "/health?x",
        "/",
        "//users//9",
        "/a/b/c",
        "/users/1/2",
        "/users/+5",
        "users/5",
    ];
    let versions = ["HTTP/1.1", "HTTP/2", "HTTPS/1", "http/1.1", ""];
    for _ in 0..300 {
        let (m, t, v) = (
            *rng.pick(&methods),
            *rng.pick(&targets),
            *rng.pick(&versions),
        );
        let line = match rng.below(8) {
            0 => format!("{m} {t}"),
            1 => format!("{m}  {t} {v}"),
            _ => format!("{m} {t} {v}"),
        };
        let (got, allocs) = run(&line);
        check!(
            format!("{line:?}: response and allocations"),
            (got, allocs),
            (reference(&line), 0)
        );
    }
}
