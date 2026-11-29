//! HTTP/1.1 requests and their parser.
//!
//! A TCP read can hold half a request, one request, or five. So the parser is a pure function over the buffer that
//! answers Incomplete, Done(request, bytes used) or Bad(error), and pipelining is just "parse again on the rest".
//! Every limit gives the same answer however the bytes are cut, and ambiguous framing (request smuggling) is a 400.

#[derive(Debug, Clone, PartialEq)]
pub enum HttpError {
    BadRequest(&'static str),
    UriTooLong,
    HeaderTooLarge,
    BodyTooLarge,
}

impl HttpError {
    pub fn status(&self) -> u16 {
        match self {
            HttpError::BadRequest(_) => 400,
            HttpError::UriTooLong => 414,
            HttpError::HeaderTooLarge => 431,
            HttpError::BodyTooLarge => 413,
        }
    }
    pub fn message(&self) -> &'static str {
        match self {
            HttpError::BadRequest(m) => m,
            HttpError::UriTooLong => "request line too long",
            HttpError::HeaderTooLarge => "request headers too large",
            HttpError::BodyTooLarge => "request body too large",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_request_line: usize,
    pub max_header_bytes: usize,
    pub max_headers: usize,
    pub max_body: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    /// `GET`, `POST`, ... as sent.
    pub method: String,
    /// The target up to `?`, not yet percent-decoded.
    pub path: String,
    /// What follows `?`, or empty.
    pub query: String,
    /// 1 for HTTP/1.1, 0 for HTTP/1.0.
    pub minor: u8,
    pub headers: Vec<(String, String)>, // names lower-cased
    /// The body, already de-chunked.
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug)]
pub enum Parsed {
    /// Need more bytes; `expect_continue` = the head is complete, asks for 100-continue and the body is not yet here.
    Incomplete {
        expect_continue: bool,
    },
    Done(Request, usize),
    Bad(HttpError),
}

pub(crate) fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Length of the content of a line whose CRLF has not arrived: a trailing CR may be the first half of it.
/// Every line limit must measure this, or the verdict depends on where the network cut the bytes.
fn unfinished_line_len(b: &[u8]) -> usize {
    b.strip_suffix(b"\r").unwrap_or(b).len()
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// Pure incremental parser: re-run it whenever more bytes arrive. Never panics on any input.
pub fn parse_request(buf: &[u8], lim: &Limits) -> Parsed {
    use HttpError::*;
    let incomplete = Parsed::Incomplete {
        expect_continue: false,
    };
    let Some(line_end) = find(buf, b"\r\n") else {
        return if unfinished_line_len(buf) > lim.max_request_line {
            Parsed::Bad(UriTooLong)
        } else {
            incomplete
        };
    };
    if line_end > lim.max_request_line {
        return Parsed::Bad(UriTooLong);
    }
    let Some(head_end) = find(buf, b"\r\n\r\n") else {
        return if buf.len() > lim.max_header_bytes {
            Parsed::Bad(HeaderTooLarge)
        } else {
            incomplete
        };
    };
    let head_len = head_end + 4;
    if head_len > lim.max_header_bytes {
        return Parsed::Bad(HeaderTooLarge);
    }
    let Ok(head) = std::str::from_utf8(&buf[..head_end]) else {
        return Parsed::Bad(BadRequest("non-UTF-8 bytes in the header block"));
    };
    let mut lines = head.split("\r\n");
    let parts: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    if parts.len() != 3 {
        return Parsed::Bad(BadRequest("malformed request line"));
    }
    let (method, target, version) = (parts[0], parts[1], parts[2]);
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Parsed::Bad(BadRequest("bad method"));
    }
    let minor = match version {
        "HTTP/1.1" => 1,
        "HTTP/1.0" => 0,
        _ => return Parsed::Bad(BadRequest("unsupported HTTP version")),
    };
    if !target.starts_with('/') {
        return Parsed::Bad(BadRequest("target must be an absolute path"));
    }
    if target.bytes().any(|b| b.is_ascii_control()) {
        return Parsed::Bad(BadRequest("control byte in the target"));
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if headers.len() >= lim.max_headers {
            return Parsed::Bad(HeaderTooLarge);
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            return Parsed::Bad(BadRequest("obsolete line folding is rejected"));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Parsed::Bad(BadRequest("header line without a colon"));
        };
        // A name must be an RFC 9110 token. "Content-Length\u{a0}" would otherwise pass as some other header: the
        // body would count as empty here, and its bytes would be read as the next request.
        if name.is_empty() || !name.bytes().all(is_token_byte) {
            return Parsed::Bad(BadRequest("bad header name"));
        }
        // A bare CR or LF left inside a value may end the line for another reader (RFC 9110 section 5.5).
        if value.contains(['\r', '\n', '\0']) {
            return Parsed::Bad(BadRequest("CR, LF or NUL in a header value"));
        }
        // Only space and tab are padding. `str::trim` would also strip a no-break space and others,
        // turning "chunked\u{a0}" into "chunked" where a proxy in front may not.
        let value = value.trim_matches([' ', '\t']);
        headers.push((name.to_ascii_lowercase(), value.to_string()));
    }
    let get = |n: &str| {
        headers
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_str())
    };
    if minor == 1 && get("host").is_none() {
        return Parsed::Bad(BadRequest("HTTP/1.1 requires a Host header"));
    }
    if headers.iter().filter(|(k, _)| k == "host").count() > 1 {
        return Parsed::Bad(BadRequest("repeated Host header"));
    }
    // HTTP/1.0 has no chunked coding, so its framing cannot be trusted (RFC 9112 section 6.1).
    if minor == 0 && get("transfer-encoding").is_some() {
        return Parsed::Bad(BadRequest("Transfer-Encoding on HTTP/1.0"));
    }
    // Content-Length: all copies must agree and be plain digits.
    let mut cl: Option<usize> = None;
    for (k, v) in &headers {
        if k == "content-length" {
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Parsed::Bad(BadRequest("bad Content-Length"));
            }
            let Ok(n) = v.parse::<usize>() else {
                return Parsed::Bad(BodyTooLarge);
            };
            if cl.is_some_and(|p| p != n) {
                return Parsed::Bad(BadRequest("conflicting Content-Length headers"));
            }
            cl = Some(n);
        }
    }
    // Reading only the first of two copies would let a proxy that reads the other one disagree about the framing.
    if headers
        .iter()
        .filter(|(k, _)| k == "transfer-encoding")
        .count()
        > 1
    {
        return Parsed::Bad(BadRequest("repeated Transfer-Encoding"));
    }
    let chunked = match get("transfer-encoding") {
        None => false,
        Some(v) if v.eq_ignore_ascii_case("chunked") => true,
        Some(_) => return Parsed::Bad(BadRequest("unsupported Transfer-Encoding")),
    };
    if chunked && cl.is_some() {
        return Parsed::Bad(BadRequest("both Content-Length and Transfer-Encoding"));
    }
    // An HTTP/1.0 client must never be sent `100 Continue` (RFC 9110 section 10.1.1).
    let expect =
        minor == 1 && get("expect").is_some_and(|v| v.eq_ignore_ascii_case("100-continue"));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut req = Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        minor,
        headers: headers.clone(),
        body: Vec::new(),
    };
    if chunked {
        return match parse_chunked(buf, head_len, lim) {
            Err(e) => Parsed::Bad(e),
            Ok(None) => Parsed::Incomplete {
                expect_continue: expect,
            },
            Ok(Some((body, used))) => {
                req.body = body;
                Parsed::Done(req, used)
            }
        };
    }
    let n = cl.unwrap_or(0);
    if n > lim.max_body {
        return Parsed::Bad(BodyTooLarge); // answered before the body is read; no 100-continue is sent
    }
    if buf.len() < head_len + n {
        return Parsed::Incomplete {
            expect_continue: expect,
        };
    }
    req.body = buf[head_len..head_len + n].to_vec();
    Parsed::Done(req, head_len + n)
}

/// Longest chunk-size line (size and extensions, without its CRLF).
pub(crate) const MAX_CHUNK_LINE: usize = 40;

/// Decode a chunked body starting at `start`. Ok(None) = need more bytes.
///
/// The body limit counts data only, so size lines and extensions could make a sender's bytes many times the body.
/// The ENCODED body is therefore capped at `max_body + max_header_bytes`. Only that many bytes are looked at: if
/// they do not finish the body, nothing more can. So the answer is the same however the bytes are cut.
fn parse_chunked(
    buf: &[u8],
    start: usize,
    lim: &Limits,
) -> Result<Option<(Vec<u8>, usize)>, HttpError> {
    let cap = start.saturating_add(lim.max_body.saturating_add(lim.max_header_bytes));
    match decode_chunks(&buf[..buf.len().min(cap)], start, lim) {
        Ok(None) if buf.len() >= cap => Err(HttpError::BodyTooLarge),
        other => other,
    }
}

fn decode_chunks(
    buf: &[u8],
    mut pos: usize,
    lim: &Limits,
) -> Result<Option<(Vec<u8>, usize)>, HttpError> {
    let mut body = Vec::new();
    loop {
        let too_long = HttpError::BadRequest("chunk size line too long");
        let Some(e) = find(&buf[pos..], b"\r\n") else {
            return if unfinished_line_len(&buf[pos..]) > MAX_CHUNK_LINE {
                Err(too_long)
            } else {
                Ok(None)
            };
        };
        if e > MAX_CHUNK_LINE {
            return Err(too_long);
        }
        let line = std::str::from_utf8(&buf[pos..pos + e])
            .map_err(|_| HttpError::BadRequest("bad chunk size"))?;
        if line.contains(['\r', '\n']) {
            return Err(HttpError::BadRequest("bare CR or LF in a chunk size line"));
        }
        // chunk extensions are ignored; only space or tab may stand between the size and the `;`
        let hex = line
            .split(';')
            .next()
            .unwrap_or("")
            .trim_end_matches([' ', '\t']);
        if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HttpError::BadRequest("bad chunk size"));
        }
        let size = usize::from_str_radix(hex, 16).unwrap_or(usize::MAX);
        pos += e + 2;
        if size == 0 {
            // Trailer section: skip lines until the empty one. The body limit does not cover these bytes, so the
            // whole section (with the final CRLF) shares the size limit of the header block.
            let start = pos;
            loop {
                let Some(e) = find(&buf[pos..], b"\r\n") else {
                    // at least one more byte is still to come
                    return if buf.len() - start >= lim.max_header_bytes {
                        Err(HttpError::HeaderTooLarge)
                    } else {
                        Ok(None)
                    };
                };
                let bare = buf[pos..pos + e].iter().any(|&b| b == b'\r' || b == b'\n');
                pos += e + 2;
                if pos - start > lim.max_header_bytes {
                    return Err(HttpError::HeaderTooLarge);
                }
                if bare {
                    return Err(HttpError::BadRequest("bare CR or LF in a trailer line"));
                }
                if e == 0 {
                    return Ok(Some((body, pos)));
                }
            }
        }
        if size > lim.max_body - body.len() {
            return Err(HttpError::BodyTooLarge);
        }
        if buf.len() < pos + size + 2 {
            return Ok(None);
        }
        if &buf[pos + size..pos + size + 2] != b"\r\n" {
            return Err(HttpError::BadRequest("chunk not terminated by CRLF"));
        }
        body.extend_from_slice(&buf[pos..pos + size]);
        pos += size + 2;
    }
}

pub(crate) fn wants_keep_alive(req: &Request) -> bool {
    // A repeated header means the same as one comma-joined value, so every copy counts.
    let has = |t: &str| {
        req.headers
            .iter()
            .filter(|(k, _)| k == "connection")
            .flat_map(|(_, v)| v.split(','))
            .any(|x| x.trim().eq_ignore_ascii_case(t))
    };
    if has("close") {
        return false;
    }
    req.minor == 1 || has("keep-alive")
}

pub(crate) fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = |c: &u8| char::from(*c).to_digit(16); // `from_str_radix` would also accept a sign: "+5"
            let [hi, lo] = b.get(i + 1..i + 3)? else {
                return None;
            };
            out.push((hex(hi)? * 16 + hex(lo)?) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lim() -> Limits {
        Limits {
            max_request_line: 64,
            max_header_bytes: 256,
            max_headers: 4,
            max_body: 16,
        }
    }

    #[test]
    fn three_requests_in_one_buffer_parse_one_after_another() {
        let mut buf: &[u8] = b"GET /a HTTP/1.1\r\nHost: h\r\n\r\nPOST /b?x=1 HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\nhiGET /c HTTP/1.1\r\nHost: h\r\n\r\n";
        let mut seen = Vec::new();
        while !buf.is_empty() {
            let Parsed::Done(req, used) = parse_request(buf, &lim()) else {
                panic!("a whole request is in the buffer");
            };
            seen.push((req.method, req.path, req.query, req.body));
            buf = &buf[used..];
        }
        assert_eq!(
            seen,
            [
                ("GET".into(), "/a".into(), "".into(), vec![]),
                ("POST".into(), "/b".into(), "x=1".into(), b"hi".to_vec()),
                ("GET".into(), "/c".into(), "".into(), vec![]),
            ]
        );
    }

    #[test]
    fn a_line_cut_between_cr_and_lf_is_not_counted_as_too_long() {
        // exactly the limit, with the CR of its CRLF already here: still Incomplete, not 414
        let mut raw =
            format!("GET /{} HTTP/1.1", "a".repeat(64 - "GET / HTTP/1.1".len())).into_bytes();
        assert_eq!(raw.len(), 64);
        raw.push(b'\r');
        assert!(matches!(
            parse_request(&raw, &lim()),
            Parsed::Incomplete { .. }
        ));
        raw.push(b'x');
        assert!(matches!(
            parse_request(&raw, &lim()),
            Parsed::Bad(HttpError::UriTooLong)
        ));
    }

    #[test]
    fn a_body_or_header_count_over_the_limit_is_refused_before_it_arrives() {
        let big = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 17\r\n\r\n";
        assert!(matches!(
            parse_request(big, &lim()),
            Parsed::Bad(HttpError::BodyTooLarge)
        ));
        let many = b"GET / HTTP/1.1\r\nHost: h\r\nA: 1\r\nB: 2\r\nC: 3\r\nD: 4\r\n\r\n";
        let Parsed::Bad(e) = parse_request(many, &lim()) else {
            panic!("five headers, four allowed")
        };
        assert_eq!(e.status(), 431);
    }
}
