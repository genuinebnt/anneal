//! A `curl -v` style printer for one exchange. The `Date` and `Host` headers are left out and each server's address
//! is shown as a name (`flaky.test`), so the transcript is the same on every run. A transport error (a timeout, a
//! reset, a body cut short) is printed and returned, never a panic.

use std::sync::Mutex;

use reqwest::{Client, RequestBuilder, header::HeaderMap};

// Servers can be given symbolic names so transcripts show `as.test` instead of a random port (deterministic output).
pub(crate) static NAMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn mask(s: &str) -> String {
    let mut o = s.to_string();
    for (a, n) in NAMES.lock().unwrap().iter() {
        o = o.replace(a.as_str(), n).replace(&a.replace(':', "%3A"), n);
    }
    o
}

/// What the checks keep of an exchange: the status and the headers. The body is printed, not kept.
pub(crate) struct Resp {
    pub(crate) status: u16,
    headers: HeaderMap,
}

impl Resp {
    pub(crate) fn h(&self, n: &str) -> String {
        self.headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    }
}

fn preview(s: &str) -> String {
    let s = s.replace('\r', "\\r").replace('\n', "\\n");
    if s.chars().count() > 170 {
        format!("{}...", s.chars().take(170).collect::<String>())
    } else {
        s
    }
}

/// Send a request and print a `curl -v` style transcript (Date omitted, Host omitted, ports masked: deterministic).
/// A transport error (timeout, reset, truncated body) is returned and printed instead of panicking.
pub(crate) async fn try_call(
    c: &Client,
    rb: RequestBuilder,
    note: &str,
) -> Result<Resp, reqwest::Error> {
    let req = rb.build().unwrap();
    let pr = |s: String| println!("{s}");
    pr(format!("\n# {note}"));
    let u = req.url();
    pr(format!(
        "> {} {}{} HTTP/1.1",
        req.method(),
        u.path(),
        u.query()
            .map(|q| mask(&format!("?{q}")))
            .unwrap_or_default()
    ));
    for (k, v) in req.headers() {
        pr(format!("> {k}: {}", mask(v.to_str().unwrap_or("<binary>"))));
    }
    if let Some(b) = req.body().and_then(|b| b.as_bytes()) {
        pr(format!(
            ">\n> {}",
            mask(&preview(&String::from_utf8_lossy(b)))
        ));
    }
    let r = match c.execute(req).await {
        Ok(r) => r,
        Err(e) => {
            pr(format!("< (no response: {})", err_kind(&e)));
            return Err(e);
        }
    };
    pr(format!("< HTTP/1.1 {}", r.status()));
    let status = r.status().as_u16();
    let headers = r.headers().clone();
    let mut hs: Vec<_> = headers
        .iter()
        .filter(|(k, _)| k.as_str() != "date")
        .collect();
    hs.sort_by_key(|(k, _)| k.as_str().to_string());
    for (k, v) in hs {
        pr(format!("< {k}: {}", mask(v.to_str().unwrap_or("<binary>"))));
    }
    let body = match r.text().await {
        Ok(b) => b,
        Err(e) => {
            pr(format!("< (body cut off: {})", err_kind(&e)));
            return Err(e);
        }
    };
    if !body.is_empty() {
        pr(format!("<\n< {}", mask(&preview(&body))));
    }
    Ok(Resp { status, headers })
}
pub(crate) fn err_kind(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "connect failed"
    } else if e.is_body() || e.is_decode() {
        "incomplete body"
    } else {
        "connection closed/reset"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_body_is_shown_on_one_cut_line() {
        let shown = preview(&format!("a\r\n{}", "b".repeat(300)));
        assert!(shown.starts_with("a\\r\\nb") && shown.ends_with("..."));
        assert_eq!(shown.chars().count(), 173);
    }
}
