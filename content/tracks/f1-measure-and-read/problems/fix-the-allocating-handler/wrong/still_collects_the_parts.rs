use std::fmt::Write;

/// Handles one request line, "METHOD /path?query HTTP/1.1", and appends one response line to `out`.
///
/// - not exactly three space-separated parts, or the third does not start with `HTTP/`: `400 bad request`
/// - a method other than GET or POST (any letter case): `405 ` and the method in capitals
/// - `/users/<digits>`: `200 users <number> <query>`, with `-` when there is no query
/// - `/health`: `200 health`
/// - anything else: `404 ` and the path
pub fn handle(line: &str, out: &mut String) {
    let parts: Vec<&str> = line.split(' ').collect();
    let (Some(&method), Some(&target), Some(&version), true) =
        (parts.first(), parts.get(1), parts.get(2), parts.len() == 3)
    else {
        out.push_str("400 bad request\n");
        return;
    };
    if !version.starts_with("HTTP/") {
        out.push_str("400 bad request\n");
        return;
    }
    if !(method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("POST")) {
        out.push_str("405 ");
        out.extend(method.chars().map(|c| c.to_ascii_uppercase()));
        out.push('\n');
        return;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    match (segments.next(), segments.next(), segments.next()) {
        (Some("users"), Some(id), None)
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) =>
        {
            match id.parse::<u64>() {
                Ok(n) => {
                    let _ = writeln!(
                        out,
                        "200 users {n} {}",
                        if query.is_empty() { "-" } else { query }
                    );
                }
                Err(_) => {
                    let _ = writeln!(out, "404 {path}");
                }
            }
        }
        (Some("health"), None, _) => out.push_str("200 health\n"),
        _ => {
            let _ = writeln!(out, "404 {path}");
        }
    }
}
