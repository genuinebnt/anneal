#![allow(dead_code)]
use pg_wire_frontend::engine::SqlEngine;
use pg_wire_frontend::msg::message;
use pg_wire_frontend::session::{Options, Session};
use std::io::{Cursor, Read, Write};

/// An in-memory connection: the client's whole script is the input, the server's replies collect in `out`.
pub struct Mem {
    pub input: Cursor<Vec<u8>>,
    pub out: Vec<u8>,
}
impl Read for Mem {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(b)
    }
}
impl Write for Mem {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.out.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn startup(user: &str) -> Vec<u8> {
    let mut body = 196608i32.to_be_bytes().to_vec();
    body.extend_from_slice(format!("user\0{user}\0database\0d\0\0").as_bytes());
    let mut v = (body.len() as i32 + 4).to_be_bytes().to_vec();
    v.extend(body);
    v
}
pub fn query(sql: &str) -> Vec<u8> {
    message(b'Q', format!("{sql}\0").as_bytes())
}
fn cs(v: &mut Vec<u8>, s: &str) {
    v.extend_from_slice(s.as_bytes());
    v.push(0);
}
pub fn parse(name: &str, sql: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cs(&mut b, name);
    cs(&mut b, sql);
    b.extend_from_slice(&0i16.to_be_bytes());
    message(b'P', &b)
}
pub fn bind(portal: &str, stmt: &str, params: &[Option<&str>]) -> Vec<u8> {
    let mut b = Vec::new();
    cs(&mut b, portal);
    cs(&mut b, stmt);
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&(params.len() as i16).to_be_bytes());
    for p in params {
        match p {
            None => b.extend_from_slice(&(-1i32).to_be_bytes()),
            Some(s) => {
                b.extend_from_slice(&(s.len() as i32).to_be_bytes());
                b.extend_from_slice(s.as_bytes());
            }
        }
    }
    b.extend_from_slice(&0i16.to_be_bytes());
    message(b'B', &b)
}
pub fn describe(kind: u8, name: &str) -> Vec<u8> {
    let mut b = vec![kind];
    cs(&mut b, name);
    message(b'D', &b)
}
pub fn execute(portal: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cs(&mut b, portal);
    b.extend_from_slice(&0i32.to_be_bytes());
    message(b'E', &b)
}
pub fn sync() -> Vec<u8> {
    message(b'S', &[])
}
pub fn terminate() -> Vec<u8> {
    message(b'X', &[])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub tag: char,
    pub body: Vec<u8>,
}

pub fn decode(mut bytes: &[u8]) -> Vec<Reply> {
    let mut v = Vec::new();
    while !bytes.is_empty() {
        let len = i32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize;
        v.push(Reply { tag: bytes[0] as char, body: bytes[5..1 + len].to_vec() });
        bytes = &bytes[1 + len..];
    }
    v
}

/// Run a client script through a session and return every reply after the startup chatter.
pub fn run_script(script: Vec<u8>, opts: Options) -> Vec<Reply> {
    let mut engine = SqlEngine::default();
    let mut io = Mem { input: Cursor::new(script), out: Vec::new() };
    let _ = Session::new(&mut io, &mut engine, opts).run();
    decode(&io.out)
}

pub fn tags(r: &[Reply]) -> String {
    r.iter().map(|m| m.tag).collect()
}
/// The text of a CommandComplete or the fields of an ErrorResponse.
pub fn text(r: &Reply) -> String {
    String::from_utf8_lossy(&r.body).replace('\0', "|")
}
/// The cells of a DataRow, as text.
pub fn cells(r: &Reply) -> Vec<Option<String>> {
    let n = i16::from_be_bytes([r.body[0], r.body[1]]) as usize;
    let mut at = 2;
    (0..n)
        .map(|_| {
            let l = i32::from_be_bytes(r.body[at..at + 4].try_into().unwrap());
            at += 4;
            if l < 0 {
                None
            } else {
                let s = String::from_utf8(r.body[at..at + l as usize].to_vec()).unwrap();
                at += l as usize;
                Some(s)
            }
        })
        .collect()
}
