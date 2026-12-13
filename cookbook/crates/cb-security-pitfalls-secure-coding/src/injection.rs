//! Input that becomes code. Each pair here passes text into a language: SQL, the shell, a program's arguments, HTML,
//! JavaScript, a URL or a log line. The fix keeps data and structure apart (bound parameters, an argument vector), or
//! encodes the text for the one context it lands in.

use std::path::Path;
use std::process::{Command, Stdio};

use rusqlite::{Connection, params};

// ---- 1. SQL injection
pub(crate) fn db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE users(name TEXT, pw_hash TEXT, secret TEXT);
         INSERT INTO users VALUES ('alice','h1','alice-secret'), ('bob','h2','bob-secret'), ('o''brien','h3','irish');",
    )
    .unwrap();
    c
}
pub(crate) fn vuln_login(c: &Connection, name: &str, hash: &str) -> rusqlite::Result<Vec<String>> {
    let sql = format!("SELECT name FROM users WHERE name = '{name}' AND pw_hash = '{hash}'");
    c.prepare(&sql)?.query_map([], |r| r.get(0))?.collect()
}
pub(crate) fn fixed_login(c: &Connection, name: &str, hash: &str) -> rusqlite::Result<Vec<String>> {
    c.prepare("SELECT name FROM users WHERE name = ?1 AND pw_hash = ?2")?
        .query_map(params![name, hash], |r| r.get(0))?
        .collect()
}
/// Identifiers and keywords CANNOT be bound as parameters: map user input to a fixed set of query fragments.
pub(crate) fn fixed_list(c: &Connection, sort: &str) -> Option<Vec<String>> {
    let column = match sort {
        "name" => "name",
        "newest" => "rowid DESC",
        _ => return None,
    };
    c.prepare(&format!("SELECT name FROM users ORDER BY {column}"))
        .ok()?
        .query_map([], |r| r.get(0))
        .ok()?
        .collect::<rusqlite::Result<_>>()
        .ok()
}

// ---- 4. command and argument injection
pub(crate) fn run(cmd: &mut Command) -> String {
    let out = cmd.stdin(Stdio::null()).output().expect("spawn");
    String::from_utf8_lossy(&out.stdout).into_owned()
}
pub(crate) fn vuln_greet(name: &str) -> String {
    run(Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("echo hello {name}")))
}
/// No shell: the string arrives in the child as exactly one argument, whatever it contains.
pub(crate) fn fixed_greet(name: &str) -> String {
    run(Command::new("/bin/echo").arg("hello").arg(name))
}
pub(crate) fn vuln_search(pattern: &str, file: &Path) -> String {
    run(Command::new("grep").arg(pattern).arg(file))
}
pub(crate) fn fixed_search(pattern: &str, file: &Path) -> String {
    // grep reads a newline in a pattern as "another pattern", and an empty pattern matches every line
    if pattern.is_empty() || pattern.contains('\n') {
        return String::new();
    }
    // -F: literal text; -e: the next argument is the pattern even if it starts with '-'; --: no options after this
    run(Command::new("grep")
        .arg("-F")
        .arg("-e")
        .arg(pattern)
        .arg("--")
        .arg(file))
}

// ---- 5. cross-site scripting: escaping depends on the CONTEXT
/// For HTML text and for QUOTED attribute values.
pub(crate) fn html_escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#39;".into(),
            c => c.to_string(),
        })
        .collect()
}
/// One query-string component: everything outside the unreserved set is percent encoded.
pub(crate) fn url_component(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
/// For the inside of a quoted JavaScript string, also safe inside <script>: only [A-Za-z0-9 ] pass through.
pub(crate) fn js_string(s: &str) -> String {
    s.encode_utf16()
        .map(|u| match u8::try_from(u) {
            Ok(b) if b.is_ascii_alphanumeric() || b == b' ' => char::from(b).to_string(),
            _ => format!("\\u{u:04x}"),
        })
        .collect()
}
/// A link target chosen by a user: allow schemes, do not block them ("javascript:" has many spellings).
pub(crate) fn safe_href(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let allowed = lower.starts_with("https://")
        || lower.starts_with("http://")
        || (url.starts_with('/') && !url.starts_with("//") && !url.contains('\\'));
    (allowed && !url.chars().any(char::is_control)).then(|| html_escape(url))
}

// ---- 14. log injection
pub(crate) fn vuln_log(user: &str) -> String {
    format!("INFO login failed user={user}\n")
}
/// Escapes newlines, other control characters and quotes; the value stays on one line inside quotes.
pub(crate) fn fixed_log(user: &str) -> String {
    format!("INFO login failed user=\"{}\"\n", user.escape_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_encoder_keeps_ordinary_text_readable() {
        assert_eq!(html_escape("Tom & Jerry"), "Tom &amp; Jerry");
        assert_eq!(url_component("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(url_component("a b"), "a%20b");
        assert_eq!(js_string("Hello 42"), "Hello 42");
        assert_eq!(fixed_log("bob"), "INFO login failed user=\"bob\"\n");
    }

    #[test]
    fn a_sort_order_comes_from_a_fixed_list() {
        let c = db();
        assert_eq!(fixed_list(&c, "name").unwrap(), ["alice", "bob", "o'brien"]);
        assert!(
            fixed_list(&c, "pw_hash").is_none(),
            "a real column, but not on the list"
        );
    }
}
