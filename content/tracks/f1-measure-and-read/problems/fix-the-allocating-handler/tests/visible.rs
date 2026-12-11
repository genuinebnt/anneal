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
fn user_with_a_query() {
    check!(
        r#"GET /users/42?verbose=1 HTTP/1.1"#,
        run("GET /users/42?verbose=1 HTTP/1.1"),
        ("200 users 42 verbose=1\n".to_string(), 0)
    );
}

#[test]
fn user_without_a_query() {
    check!(
        r#"POST /users/7 HTTP/1.1"#,
        run("POST /users/7 HTTP/1.1"),
        ("200 users 7 -\n".to_string(), 0)
    );
}

#[test]
fn health() {
    check!(
        r#"GET /health HTTP/1.1"#,
        run("GET /health HTTP/1.1"),
        ("200 health\n".to_string(), 0)
    );
}

#[test]
fn unknown_path() {
    check!(
        r#"GET /nope HTTP/1.1"#,
        run("GET /nope HTTP/1.1"),
        ("404 /nope\n".to_string(), 0)
    );
}

#[test]
fn method_not_allowed_is_uppercased() {
    check!(
        r#"put /health HTTP/1.1"#,
        run("put /health HTTP/1.1"),
        ("405 PUT\n".to_string(), 0)
    );
}

#[test]
fn two_parts_is_a_bad_request() {
    check!(
        r#"GET /health"#,
        run("GET /health"),
        ("400 bad request\n".to_string(), 0)
    );
}
