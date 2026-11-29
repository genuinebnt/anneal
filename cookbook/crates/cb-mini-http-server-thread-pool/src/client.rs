//! The test client (a blocking client with a persistent connection and pipelining) and the load generator.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use crate::histogram::Histogram;
use crate::parser::find;

pub(crate) struct Resp {
    pub(crate) status: u16,
    headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl Resp {
    pub(crate) fn header(&self, n: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_str())
    }
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Digits only, as strict as the server's parser. The client checks the server, so a "+5" from it must fail
/// here: `usize::from_str_radix` and `str::parse` would both take that sign.
fn number(s: &str, radix: u32) -> Option<usize> {
    let digits = !s.is_empty() && s.chars().all(|c| c.is_digit(radix));
    digits
        .then(|| usize::from_str_radix(s, radix).ok())
        .flatten()
}

/// Blocking client with persistent connection, leftover-byte buffer (pipelining) and a 5 s timeout on every read/write.
pub(crate) struct Client {
    pub(crate) s: TcpStream,
    pub(crate) buf: Vec<u8>,
}

impl Client {
    pub(crate) fn connect(addr: SocketAddr) -> Client {
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        s.set_nodelay(true).unwrap();
        Client { s, buf: Vec::new() }
    }
    pub(crate) fn send(&mut self, b: &[u8]) {
        self.s.write_all(b).expect("client write");
    }
    fn fill(&mut self) -> io::Result<()> {
        let mut tmp = [0u8; 16384];
        match self.s.read(&mut tmp)? {
            0 => Err(io::Error::new(ErrorKind::UnexpectedEof, "closed")),
            n => {
                self.buf.extend_from_slice(&tmp[..n]);
                Ok(())
            }
        }
    }
    fn take_line(&mut self) -> io::Result<String> {
        loop {
            if let Some(i) = find(&self.buf, b"\r\n") {
                let l = String::from_utf8_lossy(&self.buf[..i]).into_owned();
                self.buf.drain(..i + 2);
                return Ok(l);
            }
            self.fill()?;
        }
    }
    fn take_n(&mut self, n: usize) -> io::Result<Vec<u8>> {
        while self.buf.len() < n {
            self.fill()?;
        }
        Ok(self.buf.drain(..n).collect())
    }
    pub(crate) fn read_response(&mut self, head_only: bool) -> io::Result<Resp> {
        let bad = |m: &str| io::Error::new(ErrorKind::InvalidData, m.to_string());
        let end = loop {
            if let Some(i) = find(&self.buf, b"\r\n\r\n") {
                break i;
            }
            self.fill()?;
        };
        let head = String::from_utf8_lossy(&self.buf[..end]).into_owned();
        self.buf.drain(..end + 4);
        let mut lines = head.split("\r\n");
        let status: u16 = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("status line"))?;
        let headers = lines
            .filter_map(|l| {
                l.split_once(':')
                    .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            })
            .collect();
        let mut r = Resp {
            status,
            headers,
            body: Vec::new(),
        };
        if head_only || status / 100 == 1 || status == 204 || status == 304 {
            return Ok(r);
        }
        if r.header("transfer-encoding") == Some("chunked") {
            loop {
                let size = number(self.take_line()?.trim(), 16).ok_or_else(|| bad("chunk size"))?;
                if size == 0 {
                    self.take_line()?;
                    break;
                }
                r.body.extend(self.take_n(size)?);
                self.take_line()?;
            }
        } else if let Some(cl) = r.header("content-length") {
            let n = number(cl, 10).ok_or_else(|| bad("content-length"))?;
            r.body = self.take_n(n)?;
        }
        Ok(r)
    }
    pub(crate) fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Resp {
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: test\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty() || method == "POST" {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        let mut bytes = req.into_bytes();
        bytes.extend_from_slice(body);
        self.send(&bytes);
        self.read_response(method == "HEAD")
            .unwrap_or_else(|e| panic!("{method} {path}: {e}"))
    }
    pub(crate) fn get(&mut self, path: &str) -> Resp {
        self.request("GET", path, &[], b"")
    }
    /// True when the server closes the connection (EOF) within the read timeout.
    pub(crate) fn closed_by_peer(&mut self) -> bool {
        matches!(self.fill(), Err(e) if e.kind() == ErrorKind::UnexpectedEof || e.kind() == ErrorKind::ConnectionReset)
    }
}

pub(crate) struct LoadReport {
    pub(crate) name: &'static str,
    pub(crate) total: u64,
    pub(crate) ok: u64,
    secs: f64,
    pub(crate) hist: Histogram,
}

impl LoadReport {
    pub(crate) fn rps(&self) -> f64 {
        self.ok as f64 / self.secs
    }
}

/// `clients` threads, each with ONE persistent connection, each sending `per_client` GET /echo/<unique> and checking the body.
pub(crate) fn load_test(
    name: &'static str,
    addr: SocketAddr,
    clients: usize,
    per_client: usize,
) -> LoadReport {
    let hist = Arc::new(Histogram::new());
    let ok = Arc::new(AtomicU64::new(0));
    let barrier = Arc::new(Barrier::new(clients + 1));
    let handles: Vec<_> = (0..clients)
        .map(|c| {
            let (hist, ok, barrier) = (hist.clone(), ok.clone(), barrier.clone());
            thread::spawn(move || {
                let mut cl = Client::connect(addr);
                barrier.wait();
                for i in 0..per_client {
                    let word = format!("c{c}-{i}");
                    let t = Instant::now();
                    let r = cl.request("GET", &format!("/echo/{word}"), &[], b"");
                    hist.record(t.elapsed().as_micros() as u64);
                    if r.status == 200 && r.body == format!("echo:{word}").as_bytes() {
                        ok.fetch_add(1, SeqCst);
                    }
                }
            })
        })
        .collect();
    barrier.wait();
    let t = Instant::now();
    for h in handles {
        h.join().expect("client thread");
    }
    let secs = t.elapsed().as_secs_f64();
    let hist = Arc::try_unwrap(hist).ok().expect("histogram still shared");
    LoadReport {
        name,
        total: (clients * per_client) as u64,
        ok: ok.load(SeqCst),
        secs,
        hist,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A one-shot server that answers any request with `raw`, read by our client.
    fn read_canned(raw: &'static [u8]) -> io::Result<Resp> {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.write_all(raw).unwrap();
        });
        let mut c = Client::connect(addr);
        let r = c.read_response(false);
        server.join().unwrap();
        r
    }

    #[test]
    fn a_signed_chunk_size_or_content_length_is_refused() {
        let ok = read_canned(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
        );
        assert_eq!(ok.unwrap().body, b"hello");
        let signed = read_canned(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+5\r\nhello\r\n0\r\n\r\n",
        );
        assert_eq!(
            signed.err().map(|e| e.kind()),
            Some(ErrorKind::InvalidData),
            "chunk-size is 1*HEXDIG"
        );
        let ok = read_canned(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
        assert_eq!(ok.unwrap().body, b"hi");
        let signed = read_canned(b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\nhi");
        assert_eq!(
            signed.err().map(|e| e.kind()),
            Some(ErrorKind::InvalidData),
            "Content-Length is 1*DIGIT"
        );
    }
}
