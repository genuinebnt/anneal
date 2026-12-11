//! The wire format: reading what a client sends and building what the server answers.
//!
//! Every message after startup is `tag (1 byte)`, `length (4 bytes, big endian, counts itself but not the tag)`, `body`. The
//! startup message has no tag, only a length. All integers are big endian; strings end in a zero byte.

use std::io::{self, Read};

/// Refuse anything larger: a length field is attacker-controlled and must not decide how much memory is allocated.
const MAX_MESSAGE: usize = 1 << 20;

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Frontend {
    SslRequest,
    GssRequest,
    Cancel { pid: i32, key: i32 },
    Startup { params: Vec<(String, String)> },
    Password(String),
    Query(String),
    Parse { name: String, sql: String, oids: Vec<u32> },
    Bind { portal: String, stmt: String, param_formats: Vec<i16>, params: Vec<Option<Vec<u8>>>, result_formats: Vec<i16> },
    Describe { kind: u8, name: String },
    Execute { portal: String, max_rows: i32 },
    Close { kind: u8, name: String },
    Sync,
    Flush,
    Terminate,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

/// A cursor over one message body that never reads past its end.
struct Body<'a>(&'a [u8]);

impl Body<'_> {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.0.len() < n {
            return Err(bad("message body too short"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn i16(&mut self) -> io::Result<i16> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn cstr(&mut self) -> io::Result<String> {
        let end = self.0.iter().position(|b| *b == 0).ok_or_else(|| bad("string without a terminator"))?;
        let s = std::str::from_utf8(&self.0[..end]).map_err(|_| bad("string is not UTF-8"))?.to_string();
        self.0 = &self.0[end + 1..];
        Ok(s)
    }
    fn done(&self) -> io::Result<()> {
        if self.0.is_empty() { Ok(()) } else { Err(bad("trailing bytes in message")) }
    }
}

fn read_exact_vec<R: Read>(r: &mut R, n: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![0; n];
    r.read_exact(&mut v)?;
    Ok(v)
}

/// The first message of a connection: no tag, just a length and a 32-bit code (or protocol version).
pub fn read_startup<R: Read>(r: &mut R) -> io::Result<Frontend> {
    let len = i32::from_be_bytes(read_exact_vec(r, 4)?.try_into().unwrap());
    if !(8..=MAX_MESSAGE as i32).contains(&len) {
        return Err(bad("startup length out of range"));
    }
    let body = read_exact_vec(r, len as usize - 4)?;
    let mut b = Body(&body);
    match b.i32()? {
        80877103 => Ok(Frontend::SslRequest),
        80877104 => Ok(Frontend::GssRequest),
        80877102 => Ok(Frontend::Cancel { pid: b.i32()?, key: b.i32()? }),
        196608 => {
            let mut params = Vec::new();
            loop {
                let k = b.cstr()?;
                if k.is_empty() {
                    break;
                }
                params.push((k, b.cstr()?));
            }
            b.done()?;
            Ok(Frontend::Startup { params })
        }
        v => Err(bad(&format!("unsupported protocol version {}.{}", v >> 16, v & 0xffff))),
    }
}

/// Any message after startup.
pub fn read_message<R: Read>(r: &mut R) -> io::Result<Frontend> {
    let tag = read_exact_vec(r, 1)?[0];
    let len = i32::from_be_bytes(read_exact_vec(r, 4)?.try_into().unwrap());
    if !(4..=MAX_MESSAGE as i32).contains(&len) {
        return Err(bad("message length out of range"));
    }
    let body = read_exact_vec(r, len as usize - 4)?;
    let mut b = Body(&body);
    let m = match tag {
        b'Q' => Frontend::Query(b.cstr()?),
        b'p' => Frontend::Password(b.cstr()?),
        b'P' => {
            let (name, sql) = (b.cstr()?, b.cstr()?);
            let n = b.i16()?;
            let oids = (0..n.max(0)).map(|_| b.i32().map(|x| x as u32)).collect::<io::Result<_>>()?;
            Frontend::Parse { name, sql, oids }
        }
        b'B' => {
            let (portal, stmt) = (b.cstr()?, b.cstr()?);
            let nf = b.i16()?;
            let param_formats = (0..nf.max(0)).map(|_| b.i16()).collect::<io::Result<_>>()?;
            let np = b.i16()?;
            let mut params = Vec::new();
            for _ in 0..np.max(0) {
                let l = b.i32()?;
                params.push(if l < 0 { None } else { Some(b.take(l as usize)?.to_vec()) });
            }
            let nr = b.i16()?;
            let result_formats = (0..nr.max(0)).map(|_| b.i16()).collect::<io::Result<_>>()?;
            Frontend::Bind { portal, stmt, param_formats, params, result_formats }
        }
        b'D' => Frontend::Describe { kind: b.u8()?, name: b.cstr()? },
        b'E' => Frontend::Execute { portal: b.cstr()?, max_rows: b.i32()? },
        b'C' => Frontend::Close { kind: b.u8()?, name: b.cstr()? },
        b'S' => Frontend::Sync,
        b'H' => Frontend::Flush,
        b'X' => Frontend::Terminate,
        t => return Err(bad(&format!("unknown message tag {:?}", t as char))),
    };
    b.done()?;
    Ok(m)
}

// ---- what the server sends ---------------------------------------------------------------------------------------

pub fn message(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 5);
    v.push(tag);
    v.extend_from_slice(&(body.len() as i32 + 4).to_be_bytes());
    v.extend_from_slice(body);
    v
}

fn cstr(v: &mut Vec<u8>, s: &str) {
    v.extend_from_slice(s.as_bytes());
    v.push(0);
}

pub fn auth_ok() -> Vec<u8> {
    message(b'R', &0i32.to_be_bytes())
}
pub fn auth_cleartext() -> Vec<u8> {
    message(b'R', &3i32.to_be_bytes())
}
pub fn parameter_status(k: &str, v: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cstr(&mut b, k);
    cstr(&mut b, v);
    message(b'S', &b)
}
pub fn backend_key(pid: i32, key: i32) -> Vec<u8> {
    let mut b = pid.to_be_bytes().to_vec();
    b.extend_from_slice(&key.to_be_bytes());
    message(b'K', &b)
}
/// `status` is 'I' (idle), 'T' (in a transaction) or 'E' (in a failed transaction).
pub fn ready_for_query(status: u8) -> Vec<u8> {
    message(b'Z', &[status])
}
pub fn command_complete(tag: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cstr(&mut b, tag);
    message(b'C', &b)
}
pub fn row_description(cols: &[(String, u32)]) -> Vec<u8> {
    let mut b = (cols.len() as i16).to_be_bytes().to_vec();
    for (name, oid) in cols {
        cstr(&mut b, name);
        b.extend_from_slice(&0i32.to_be_bytes()); // table oid
        b.extend_from_slice(&0i16.to_be_bytes()); // column number
        b.extend_from_slice(&(*oid as i32).to_be_bytes());
        let size: i16 = match *oid {
            16 => 1,
            20 => 8,
            _ => -1,
        };
        b.extend_from_slice(&size.to_be_bytes());
        b.extend_from_slice(&(-1i32).to_be_bytes()); // type modifier
        b.extend_from_slice(&0i16.to_be_bytes()); // text format
    }
    message(b'T', &b)
}
pub fn data_row(cells: &[Option<String>]) -> Vec<u8> {
    let mut b = (cells.len() as i16).to_be_bytes().to_vec();
    for c in cells {
        match c {
            None => b.extend_from_slice(&(-1i32).to_be_bytes()),
            Some(s) => {
                b.extend_from_slice(&(s.len() as i32).to_be_bytes());
                b.extend_from_slice(s.as_bytes());
            }
        }
    }
    message(b'D', &b)
}
pub fn parameter_description(oids: &[u32]) -> Vec<u8> {
    let mut b = (oids.len() as i16).to_be_bytes().to_vec();
    for o in oids {
        b.extend_from_slice(&(*o as i32).to_be_bytes());
    }
    message(b't', &b)
}
pub fn error_response(severity: &str, code: &str, text: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for (f, v) in [(b'S', severity), (b'V', severity), (b'C', code), (b'M', text)] {
        b.push(f);
        cstr(&mut b, v);
    }
    b.push(0);
    message(b'E', &b)
}
pub fn empty_query() -> Vec<u8> {
    message(b'I', &[])
}
pub fn no_data() -> Vec<u8> {
    message(b'n', &[])
}
pub fn parse_complete() -> Vec<u8> {
    message(b'1', &[])
}
pub fn bind_complete() -> Vec<u8> {
    message(b'2', &[])
}
pub fn close_complete() -> Vec<u8> {
    message(b'3', &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_for_query_is_exactly_six_bytes() {
        assert_eq!(ready_for_query(b'I'), [b'Z', 0, 0, 0, 5, b'I']);
    }

    #[test]
    fn a_startup_message_decodes_with_its_parameters() {
        let mut body = 196608i32.to_be_bytes().to_vec();
        body.extend_from_slice(b"user\0ann\0database\0db\0\0");
        let mut wire = (body.len() as i32 + 4).to_be_bytes().to_vec();
        wire.extend(body);
        assert_eq!(
            read_startup(&mut &wire[..]).unwrap(),
            Frontend::Startup { params: vec![("user".into(), "ann".into()), ("database".into(), "db".into())] }
        );
    }

    #[test]
    fn the_ssl_request_is_eight_known_bytes() {
        assert_eq!(read_startup(&mut &[0, 0, 0, 8, 4, 210, 22, 47][..]).unwrap(), Frontend::SslRequest);
    }

    #[test]
    fn lengths_are_checked_before_memory_is_allocated() {
        assert!(read_message(&mut &[b'Q', 0x7f, 0xff, 0xff, 0xff][..]).is_err());
        assert!(read_message(&mut &[b'Q', 0, 0, 0, 3][..]).is_err());
        // a body that ends mid-string
        assert!(read_message(&mut &[b'Q', 0, 0, 0, 7, b'a', b'b', b'c'][..]).is_err());
    }

    #[test]
    fn a_bind_message_round_trips_its_nulls() {
        let mut body = Vec::new();
        for s in ["", "s1"] {
            body.extend_from_slice(s.as_bytes());
            body.push(0);
        }
        body.extend_from_slice(&0i16.to_be_bytes()); // no format codes
        body.extend_from_slice(&2i16.to_be_bytes());
        body.extend_from_slice(&(-1i32).to_be_bytes()); // NULL
        body.extend_from_slice(&2i32.to_be_bytes());
        body.extend_from_slice(b"42");
        body.extend_from_slice(&0i16.to_be_bytes());
        let wire = message(b'B', &body);
        match read_message(&mut &wire[..]).unwrap() {
            Frontend::Bind { params, .. } => assert_eq!(params, vec![None, Some(b"42".to_vec())]),
            m => panic!("{m:?}"),
        }
    }
}
