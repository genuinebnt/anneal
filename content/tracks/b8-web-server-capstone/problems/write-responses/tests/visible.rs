use solution::*;

/// A response as a client reads it off the wire.
#[allow(dead_code)]
#[derive(Debug, Clone)]
struct Wire {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

#[allow(dead_code)]
impl Wire {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn count(&self, name: &str) -> usize {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .count()
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Reads responses from any byte source, keeping what belongs to the next one.
#[allow(dead_code)]
struct Reader<R: std::io::Read> {
    source: R,
    buf: Vec<u8>,
}

#[allow(dead_code)]
impl<R: std::io::Read> Reader<R> {
    fn new(source: R) -> Self {
        Reader {
            source,
            buf: Vec::new(),
        }
    }

    fn fill(&mut self) -> Result<(), String> {
        let mut chunk = [0u8; 8192];
        match self.source.read(&mut chunk) {
            Ok(0) => Err(format!(
                "the stream ended; unread bytes: {:?}",
                String::from_utf8_lossy(&self.buf)
            )),
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                Ok(())
            }
            Err(e) => Err(format!(
                "read failed: {e}; unread bytes: {:?}",
                String::from_utf8_lossy(&self.buf)
            )),
        }
    }

    fn until(&mut self, mark: &[u8]) -> Result<Vec<u8>, String> {
        loop {
            if let Some(i) = self.buf.windows(mark.len()).position(|w| w == mark) {
                let piece = self.buf[..i].to_vec();
                self.buf.drain(..i + mark.len());
                return Ok(piece);
            }
            self.fill()?;
        }
    }

    fn take(&mut self, n: usize) -> Result<Vec<u8>, String> {
        while self.buf.len() < n {
            self.fill()?;
        }
        Ok(self.buf.drain(..n).collect())
    }

    /// The next response. `head_only`: it answers a HEAD request, so no body follows.
    fn next(&mut self, head_only: bool) -> Result<Wire, String> {
        let head = String::from_utf8(self.until(b"\r\n\r\n")?).map_err(|e| e.to_string())?;
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or("");
        if !first.starts_with("HTTP/1.1 ") {
            return Err(format!("bad status line {first:?}"));
        }
        let status: u16 = first
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("bad status line {first:?}"))?;
        let mut headers = Vec::new();
        for line in lines {
            let (k, v) = line
                .split_once(':')
                .ok_or_else(|| format!("bad header line {line:?}"))?;
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
        let mut wire = Wire {
            status,
            headers,
            body: Vec::new(),
        };
        if head_only || status < 200 || status == 204 || status == 304 {
            return Ok(wire);
        }
        if wire
            .header("transfer-encoding")
            .is_some_and(|v| v.eq_ignore_ascii_case("chunked"))
        {
            loop {
                let line = self.until(b"\r\n")?;
                let size = usize::from_str_radix(&String::from_utf8_lossy(&line), 16)
                    .map_err(|e| format!("bad chunk size: {e}"))?;
                if size == 0 {
                    if !self.until(b"\r\n")?.is_empty() {
                        return Err("unexpected trailer".into());
                    }
                    return Ok(wire);
                }
                wire.body.extend(self.take(size)?);
                if self.take(2)? != b"\r\n" {
                    return Err("chunk not followed by CRLF".into());
                }
            }
        }
        let length = wire
            .header("content-length")
            .ok_or("a response with a body needs Content-Length or chunked encoding")?;
        let n: usize = length
            .parse()
            .map_err(|_| format!("bad Content-Length {length:?}"))?;
        wire.body = self.take(n)?;
        Ok(wire)
    }

    /// True when nothing is left over and the other side has closed cleanly.
    fn at_end(&mut self) -> bool {
        if !self.buf.is_empty() {
            return false;
        }
        let mut one = [0u8; 1];
        matches!(self.source.read(&mut one), Ok(0))
    }
}

/// The single response in `bytes`, which must contain nothing else.
#[allow(dead_code)]
fn decode(bytes: &[u8], head_only: bool) -> Wire {
    let mut reader = Reader::new(bytes);
    let wire = reader.next(head_only).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        reader.at_end(),
        "bytes left after the response: {:?}",
        String::from_utf8_lossy(&reader.buf)
    );
    wire
}

fn send(response: Response, head_only: bool, keep_alive: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let n = write_response(&mut out, response, head_only, keep_alive).expect("writing to a Vec");
    assert_eq!(n as usize, out.len(), "returned byte count");
    out
}

#[test]
fn a_text_response() {
    let w = decode(&send(Response::text(200, "hi"), false, true), false);
    check!(
        "200 text",
        (
            w.status,
            w.text(),
            w.header("content-length"),
            w.header("connection")
        ),
        (200, "hi".to_string(), Some("2"), Some("keep-alive"))
    );
}

#[test]
fn the_status_line_has_the_reason() {
    let out = send(Response::new(404), false, false);
    check!(
        "first line",
        String::from_utf8_lossy(&out)
            .lines()
            .next()
            .map(str::to_string),
        Some("HTTP/1.1 404 Not Found".to_string())
    );
    check!(
        "closing",
        decode(&out, false).header("connection").map(str::to_string),
        Some("close".to_string())
    );
}

#[test]
fn head_sends_the_length_but_no_body() {
    let w = decode(&send(Response::text(200, "hello"), true, true), true);
    check!(
        "HEAD",
        (w.header("content-length"), w.body.len()),
        (Some("5"), 0)
    );
}

#[test]
fn a_stream_is_sent_in_chunks() {
    let pieces = (0..3).map(|i| format!("line {i}\n").into_bytes());
    let w = decode(&send(Response::new(200).stream(pieces), false, true), false);
    check!(
        "three pieces",
        (
            w.header("transfer-encoding"),
            w.header("content-length"),
            w.text()
        ),
        (
            Some("chunked"),
            None,
            "line 0\nline 1\nline 2\n".to_string()
        )
    );
}

#[test]
fn error_responses_carry_their_status() {
    check!(
        "431",
        decode(
            &send(error_response(HttpError::HeaderTooLarge), false, false),
            false
        )
        .status,
        431
    );
}
