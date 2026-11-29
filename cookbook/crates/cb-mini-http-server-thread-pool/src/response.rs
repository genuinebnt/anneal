//! Responses and the writer: status line, headers, and a body that is bytes or a stream (chunked on HTTP/1.1, ended
//! by closing the connection on HTTP/1.0). A header holding CR or LF is never written.

use std::io::{self, ErrorKind, Write};

use crate::parser::HttpError;

pub(crate) enum Body {
    Empty,
    Bytes(Vec<u8>),
    Stream(Box<dyn Iterator<Item = Vec<u8>> + Send>),
}

pub(crate) struct Response {
    pub(crate) status: u16,
    headers: Vec<(String, String)>,
    body: Body,
}

impl Response {
    pub(crate) fn new(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: Body::Empty,
        }
    }
    pub(crate) fn text(status: u16, s: impl Into<String>) -> Response {
        Response::new(status)
            .header("Content-Type", "text/plain; charset=utf-8")
            .bytes(s.into().into_bytes())
    }
    pub(crate) fn bytes(mut self, b: Vec<u8>) -> Response {
        self.body = Body::Bytes(b);
        self
    }
    pub(crate) fn header(mut self, k: &str, v: impl Into<String>) -> Response {
        self.headers.push((k.to_string(), v.into()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        206 => "Partial Content",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        414 => "URI Too Long",
        416 => "Range Not Satisfiable",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// HTTP/1.0 has no chunked coding, so a streamed body sent to such a client has no length: closing ends it.
pub(crate) fn can_keep_alive(minor: u8, resp: &Response) -> bool {
    minor >= 1 || !matches!(resp.body, Body::Stream(_))
}

/// Serialise a response for a client speaking HTTP/1.`minor`. `head_only` (HEAD) sends the same headers, including Content-Length, but no body.
/// Works on any `Write`, so the tokio server reuses it with a `Vec<u8>`.
pub(crate) fn write_response<W: Write>(
    w: &mut W,
    resp: Response,
    head_only: bool,
    keep_alive: bool,
    minor: u8,
) -> io::Result<u64> {
    // A CR or LF in a header would let whoever supplied the text add headers, or a whole second response.
    if resp
        .headers
        .iter()
        .any(|(k, v)| k.contains(['\r', '\n']) || v.contains(['\r', '\n']))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "CR or LF in a header",
        ));
    }
    let keep_alive = keep_alive && can_keep_alive(minor, &resp);
    let mut out: Vec<u8> = Vec::with_capacity(256);
    write!(
        out,
        "HTTP/1.1 {} {}\r\nServer: mini-http/1.0\r\n",
        resp.status,
        reason(resp.status)
    )?;
    for (k, v) in &resp.headers {
        write!(out, "{k}: {v}\r\n")?;
    }
    write!(
        out,
        "Connection: {}\r\n",
        if keep_alive { "keep-alive" } else { "close" }
    )?;
    let bodyless = resp.status / 100 == 1 || resp.status == 204 || resp.status == 304;
    let body = if bodyless { Body::Empty } else { resp.body };
    match body {
        Body::Stream(chunks) => {
            let chunked = minor >= 1;
            if chunked {
                out.extend_from_slice(b"Transfer-Encoding: chunked\r\n");
            }
            out.extend_from_slice(b"\r\n");
            let mut total = out.len() as u64;
            w.write_all(&out)?;
            if !head_only {
                for c in chunks.filter(|c| !c.is_empty()) {
                    let f = if chunked {
                        let mut f = format!("{:x}\r\n", c.len()).into_bytes();
                        f.extend_from_slice(&c);
                        f.extend_from_slice(b"\r\n");
                        f
                    } else {
                        c
                    };
                    w.write_all(&f)?;
                    w.flush()?; // each chunk leaves immediately: that is what "streaming" means
                    total += f.len() as u64;
                }
                if chunked {
                    w.write_all(b"0\r\n\r\n")?;
                    total += 5;
                }
            }
            Ok(total)
        }
        other => {
            let bytes = if let Body::Bytes(b) = other {
                b
            } else {
                Vec::new()
            };
            if !bodyless {
                write!(out, "Content-Length: {}\r\n", bytes.len())?;
            }
            out.extend_from_slice(b"\r\n");
            if !head_only {
                out.extend_from_slice(&bytes);
            }
            w.write_all(&out)?;
            Ok(out.len() as u64)
        }
    }
}

pub(crate) fn error_response(e: &HttpError) -> Response {
    Response::text(
        e.status(),
        format!("{} {}: {}\n", e.status(), reason(e.status()), e.message()),
    )
}

impl Response {
    pub(crate) fn body_stream(
        mut self,
        it: impl Iterator<Item = Vec<u8>> + Send + 'static,
    ) -> Response {
        self.body = Body::Stream(Box::new(it));
        self
    }
}

#[cfg(test)]
impl Response {
    pub(crate) fn has_header(&self, k: &str, v: &str) -> bool {
        self.headers.iter().any(|(hk, hv)| hk == k && hv == v)
    }
    pub(crate) fn header_values(&self, k: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(hk, _)| hk == k)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream() -> Response {
        Response::new(200).body_stream(["ab", "c"].map(|s| s.as_bytes().to_vec()).into_iter())
    }

    fn wire(resp: Response, head_only: bool, minor: u8) -> String {
        let mut out = Vec::new();
        write_response(&mut out, resp, head_only, true, minor).expect("write into a Vec");
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_stream_is_chunked_on_http_1_1_and_ended_by_close_on_http_1_0() {
        let new = wire(stream(), false, 1);
        assert!(
            new.contains("Transfer-Encoding: chunked")
                && new.ends_with("2\r\nab\r\n1\r\nc\r\n0\r\n\r\n")
        );
        let old = wire(stream(), false, 0);
        assert!(!old.contains("Transfer-Encoding") && old.contains("Connection: close"));
        assert!(old.ends_with("\r\n\r\nabc"));
    }

    #[test]
    fn head_sends_the_length_but_no_body() {
        let w = wire(Response::text(200, "hello"), true, 1);
        assert!(w.contains("Content-Length: 5") && w.ends_with("\r\n\r\n"));
    }
}
