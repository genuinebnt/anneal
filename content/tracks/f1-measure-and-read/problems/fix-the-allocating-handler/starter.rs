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
    if parts.len() != 3 || !parts[2].starts_with("HTTP/") {
        out.push_str(&String::from("400 bad request\n"));
        return;
    }
    let method = parts[0].to_ascii_uppercase();
    if method != "GET" && method != "POST" {
        out.push_str(&format!("405 {method}\n"));
        return;
    }
    let (path, query) = match parts[1].split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (parts[1].to_string(), String::new()),
    };
    let segments: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    let response = match segments
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["users", id] if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
            match id.parse::<u64>() {
                Ok(n) => {
                    let q = if query.is_empty() {
                        "-".to_string()
                    } else {
                        query.clone()
                    };
                    format!("200 users {n} {q}\n")
                }
                Err(_) => format!("404 {path}\n"),
            }
        }
        ["health"] => "200 health\n".to_string(),
        _ => format!("404 {path}\n"),
    };
    let _ = write!(out, "{response}");
}
