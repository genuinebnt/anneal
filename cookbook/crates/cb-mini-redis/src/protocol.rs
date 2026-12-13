//! Stage 1, the wire format. RESP2 frames, an incremental parser and the encoder.
//!
//! The parser is incremental: `Ok(None)` means "I need more bytes". Every length the client declares is
//! untrusted, so it is checked against [`Limits`] BEFORE the parser waits for the bytes or allocates them.
//! Commands arrive as RESP arrays of bulk strings, or as a plain "inline" line that people type by hand.
//! The CRC32 and hex helpers at the end are small codecs that the snapshot and DEBUG use.

pub(crate) type B = Vec<u8>;

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Simple(String),
    Error(String),
    Int(i64),
    Bulk(B),
    Null,
    Array(Vec<Frame>),
    NullArray,
}

impl Frame {
    pub fn ok() -> Frame {
        Frame::Simple("OK".into())
    }
    pub fn err(s: impl Into<String>) -> Frame {
        Frame::Error(s.into())
    }
    pub fn bulk(b: impl AsRef<[u8]>) -> Frame {
        Frame::Bulk(b.as_ref().to_vec())
    }
    pub(crate) fn bulks<I: IntoIterator<Item = B>>(it: I) -> Frame {
        Frame::Array(it.into_iter().map(Frame::Bulk).collect())
    }
    pub fn text(&self) -> String {
        match self {
            Frame::Simple(s) | Frame::Error(s) => s.clone(),
            Frame::Bulk(b) => String::from_utf8_lossy(b).into_owned(),
            Frame::Int(n) => n.to_string(),
            other => format!("{other:?}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ProtoError {
    BadInteger,
    BadLength,
    BadTerminator,
    InvalidUtf8,
    TooLarge(&'static str),
    TooDeep,
    LineTooLong,
    BadType(u8),
    ExpectedBulk(u8),
}

impl std::fmt::Display for ProtoError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ProtoError::BadInteger => write!(f, "invalid integer"),
            ProtoError::BadLength => write!(f, "invalid length"),
            ProtoError::BadTerminator => write!(f, "expected CRLF after bulk payload"),
            ProtoError::InvalidUtf8 => write!(f, "invalid UTF-8 in a line frame"),
            ProtoError::TooLarge(w) => write!(f, "{w} exceeds the configured limit"),
            ProtoError::TooDeep => write!(f, "nesting too deep"),
            ProtoError::LineTooLong => write!(f, "too big inline request"),
            ProtoError::BadType(b) => write!(f, "unknown frame type byte {b}"),
            ProtoError::ExpectedBulk(b) => write!(f, "expected '$', got '{}'", *b as char),
        }
    }
}

/// Every length on the wire is untrusted. Real Redis allows 512 MiB bulks and 1M-element arrays; we default lower.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    pub(crate) max_line: usize,
    pub(crate) max_query: usize, // one whole command, complete or not: bounds what a connection must buffer to finish it
    pub(crate) max_bulk: usize,
    pub(crate) max_array: usize,
    pub(crate) max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_line: 64 * 1024,
            max_query: 4 << 20,
            max_bulk: 1 << 20,
            max_array: 1 << 16,
            max_depth: 8,
        }
    }
}

type Parsed = Result<Option<(Frame, usize)>, ProtoError>;

/// A CRLF-terminated line. The limit applies even before the CRLF arrives, or a peer could make us buffer forever.
fn take_line<'a>(buf: &'a [u8], lim: &Limits) -> Result<Option<(&'a [u8], usize)>, ProtoError> {
    match buf.windows(2).position(|w| w == b"\r\n") {
        Some(i) if i > lim.max_line => Err(ProtoError::LineTooLong),
        Some(i) => Ok(Some((&buf[..i], i + 2))),
        // a trailing '\r' may be half of the CRLF, so it does not count yet
        None if buf.len() - usize::from(buf.ends_with(b"\r")) > lim.max_line => {
            Err(ProtoError::LineTooLong)
        }
        None => Ok(None),
    }
}

/// Strict decimal: Rust's `parse` accepts a leading '+', RESP (and Redis' string2ll) does not.
pub(crate) fn parse_dec(b: &[u8]) -> Option<i64> {
    if b.first() == Some(&b'+') {
        return None;
    }
    std::str::from_utf8(b).ok()?.parse().ok()
}

/// Incremental parse of ONE frame at the start of `buf`: `Ok(None)` = need more bytes, `Err` = poisoned stream.
fn parse_at(buf: &[u8], depth: usize, lim: &Limits) -> Parsed {
    let Some(&first) = buf.first() else {
        return Ok(None);
    };
    if !matches!(first, b'+' | b'-' | b':' | b'$' | b'*') {
        return Err(ProtoError::BadType(first));
    }
    let Some((line, used)) = take_line(buf, lim)? else {
        return Ok(None);
    };
    let body = &line[1..];
    let text = || String::from_utf8(body.to_vec()).map_err(|_| ProtoError::InvalidUtf8);
    match first {
        b'+' => Ok(Some((Frame::Simple(text()?), used))),
        b'-' => Ok(Some((Frame::Error(text()?), used))),
        b':' => Ok(Some((
            Frame::Int(parse_dec(body).ok_or(ProtoError::BadInteger)?),
            used,
        ))),
        b'$' => {
            let n = parse_dec(body).ok_or(ProtoError::BadInteger)?;
            if n == -1 {
                return Ok(Some((Frame::Null, used)));
            }
            let n = usize::try_from(n).map_err(|_| ProtoError::BadLength)?;
            if n > lim.max_bulk {
                return Err(ProtoError::TooLarge("bulk string")); // checked BEFORE waiting for the payload
            }
            if buf.len() < used + n + 2 {
                return Ok(None);
            }
            if &buf[used + n..used + n + 2] != b"\r\n" {
                return Err(ProtoError::BadTerminator);
            }
            Ok(Some((
                Frame::Bulk(buf[used..used + n].to_vec()),
                used + n + 2,
            )))
        }
        _ => {
            let n = parse_dec(body).ok_or(ProtoError::BadInteger)?;
            if n == -1 {
                return Ok(Some((Frame::NullArray, used)));
            }
            let n = usize::try_from(n).map_err(|_| ProtoError::BadLength)?;
            if n > lim.max_array {
                return Err(ProtoError::TooLarge("array"));
            }
            if depth >= lim.max_depth {
                return Err(ProtoError::TooDeep);
            }
            let mut items = Vec::with_capacity(n.min(64)); // never allocate from a declared count
            let mut pos = used;
            for _ in 0..n {
                match parse_at(&buf[pos..], depth + 1, lim)? {
                    Some((f, c)) => {
                        items.push(f);
                        pos += c;
                    }
                    None => return Ok(None),
                }
            }
            Ok(Some((Frame::Array(items), pos)))
        }
    }
}

pub(crate) fn parse(buf: &[u8], lim: &Limits) -> Parsed {
    parse_at(buf, 0, lim)
}

pub(crate) type Command = Result<Option<(Vec<B>, usize)>, ProtoError>;

/// Server side: a command is `*n` + n bulk strings, or an "inline" line (`PING\r\n`) as typed into telnet.
/// `buf` may hold several commands; `max_query` applies to the first one, whether or not it is complete.
pub(crate) fn parse_command(buf: &[u8], lim: &Limits) -> Command {
    let parsed = parse_one_command(buf, lim)?;
    if parsed.as_ref().map_or(buf.len(), |(_, used)| *used) > lim.max_query {
        return Err(ProtoError::TooLarge("command"));
    }
    Ok(parsed)
}

fn parse_one_command(buf: &[u8], lim: &Limits) -> Command {
    let Some(&first) = buf.first() else {
        return Ok(None);
    };
    if first != b'*' {
        let Some(nl) = buf.iter().position(|&b| b == b'\n') else {
            return if buf.len() - usize::from(buf.ends_with(b"\r")) > lim.max_line {
                Err(ProtoError::LineTooLong)
            } else {
                Ok(None)
            };
        };
        let line = buf[..nl].strip_suffix(b"\r").unwrap_or(&buf[..nl]);
        if line.len() > lim.max_line {
            return Err(ProtoError::LineTooLong);
        }
        let words = line
            .split(|b| b.is_ascii_whitespace())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_vec())
            .collect();
        return Ok(Some((words, nl + 1)));
    }
    match parse(buf, lim)? {
        None => Ok(None),
        Some((Frame::NullArray, used)) => Ok(Some((vec![], used))),
        Some((Frame::Array(items), used)) => {
            let mut args = Vec::with_capacity(items.len());
            for it in items {
                match it {
                    Frame::Bulk(b) => args.push(b),
                    Frame::Simple(_) => return Err(ProtoError::ExpectedBulk(b'+')),
                    Frame::Error(_) => return Err(ProtoError::ExpectedBulk(b'-')),
                    Frame::Int(_) => return Err(ProtoError::ExpectedBulk(b':')),
                    _ => return Err(ProtoError::ExpectedBulk(b'*')),
                }
            }
            Ok(Some((args, used)))
        }
        Some(_) => Err(ProtoError::BadType(first)),
    }
}

pub(crate) fn encode(frame: &Frame, out: &mut Vec<u8>) {
    let line = |out: &mut Vec<u8>, tag: u8, body: &[u8]| {
        out.push(tag);
        out.extend_from_slice(body);
        out.extend_from_slice(b"\r\n");
    };
    match frame {
        // error texts quote client input: a CR or LF in a line frame would start a second, forged reply
        Frame::Simple(s) => line(out, b'+', s.replace(['\r', '\n'], " ").as_bytes()),
        Frame::Error(s) => line(out, b'-', s.replace(['\r', '\n'], " ").as_bytes()),
        Frame::Int(n) => line(out, b':', n.to_string().as_bytes()),
        Frame::Null => line(out, b'$', b"-1"),
        Frame::NullArray => line(out, b'*', b"-1"),
        Frame::Bulk(b) => {
            line(out, b'$', b.len().to_string().as_bytes());
            out.extend_from_slice(b);
            out.extend_from_slice(b"\r\n");
        }
        Frame::Array(items) => {
            line(out, b'*', items.len().to_string().as_bytes());
            items.iter().for_each(|f| encode(f, out));
        }
    }
}

pub(crate) fn encode_cmd<S: AsRef<[u8]>>(args: &[S]) -> Vec<u8> {
    let mut out = Vec::new();
    encode(
        &Frame::Array(args.iter().map(Frame::bulk).collect()),
        &mut out,
    );
    out
}

pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) fn unhex(s: &[u8]) -> Option<B> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    // One hex digit at a time. `u8::from_str_radix` would also take a sign, so "+f" would decode.
    let nibble = |c: u8| char::from(c).to_digit(16);
    s.chunks(2)
        .map(|p| Some((nibble(p[0])? * 16 + nibble(p[1])?) as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_cut_short_anywhere_asks_for_more_bytes() {
        let wire = encode_cmd(&["SET", "key", "value"]);
        let lim = Limits::default();
        for cut in 0..wire.len() {
            assert_eq!(parse_command(&wire[..cut], &lim), Ok(None), "cut at {cut}");
        }
        let args: Vec<B> = vec![b"SET".to_vec(), b"key".to_vec(), b"value".to_vec()];
        assert_eq!(parse_command(&wire, &lim), Ok(Some((args, wire.len()))));
    }

    #[test]
    fn an_inline_command_splits_on_whitespace() {
        let (args, used) = parse_command(b"SET  k v\r\nPING", &Limits::default())
            .unwrap()
            .unwrap();
        assert_eq!(args, vec![b"SET".to_vec(), b"k".to_vec(), b"v".to_vec()]);
        assert_eq!(used, 10, "the second command stays in the buffer");
    }

    #[test]
    fn a_huge_declared_length_is_refused_before_its_bytes_arrive() {
        assert_eq!(
            parse(b"$999999999\r\n", &Limits::default()),
            Err(ProtoError::TooLarge("bulk string"))
        );
    }

    #[test]
    fn crc32_gives_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            unhex(hex(b"\x00\xffab").as_bytes()),
            Some(b"\x00\xffab".to_vec())
        );
        assert_eq!(unhex(b"+f"), None, "a sign is not a hex digit");
        assert_eq!(unhex(b"0g"), None);
    }
}
