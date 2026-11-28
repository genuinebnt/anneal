//! Stage 13, a small async client. The demo and every socket check talk to the server through it.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::protocol::{Frame, Limits, encode_cmd, parse};

pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(10);

fn timed_out(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("{what} timed out"))
}

pub struct Client {
    s: TcpStream,
    buf: Vec<u8>,
}

impl Client {
    pub async fn connect(addr: SocketAddr) -> io::Result<Client> {
        let s = tokio::time::timeout(IO_TIMEOUT, TcpStream::connect(addr))
            .await
            .map_err(|_| timed_out("connect"))??;
        s.set_nodelay(true)?;
        Ok(Client { s, buf: Vec::new() })
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        tokio::time::timeout(IO_TIMEOUT, self.s.write_all(bytes))
            .await
            .map_err(|_| timed_out("write"))?
    }

    /// Read exactly one reply frame (replies are parsed incrementally from whatever the socket delivers).
    pub async fn read_frame(&mut self) -> io::Result<Frame> {
        let lim = Limits {
            max_bulk: 64 << 20,
            max_array: 1 << 24,
            max_depth: 16,
            ..Limits::default()
        };
        loop {
            match parse(&self.buf, &lim) {
                Ok(Some((f, used))) => {
                    self.buf.drain(..used);
                    return Ok(f);
                }
                Ok(None) => {}
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            }
            let n = tokio::time::timeout(IO_TIMEOUT, self.s.read_buf(&mut self.buf))
                .await
                .map_err(|_| timed_out("read"))??;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }

    pub async fn cmd<S: AsRef<[u8]>>(&mut self, args: &[S]) -> io::Result<Frame> {
        self.send_raw(&encode_cmd(args)).await?;
        self.read_frame().await
    }

    /// Send every command in ONE write, then read all replies: that is pipelining.
    pub async fn pipeline<S: AsRef<[u8]>>(&mut self, cmds: &[Vec<S>]) -> io::Result<Vec<Frame>> {
        let mut out = Vec::new();
        cmds.iter().for_each(|c| out.extend(encode_cmd(c)));
        self.send_raw(&out).await?;
        let mut replies = Vec::with_capacity(cmds.len());
        for _ in cmds {
            replies.push(self.read_frame().await?);
        }
        Ok(replies)
    }

    /// true when the server closes the connection (EOF or reset) within the timeout
    pub(crate) async fn closed_by_peer(&mut self) -> bool {
        let mut b = [0u8; 64];
        matches!(
            tokio::time::timeout(Duration::from_secs(5), self.s.read(&mut b)).await,
            Ok(Ok(0)) | Ok(Err(_))
        )
    }

    async fn info(&mut self) -> io::Result<HashMap<String, String>> {
        let text = self.cmd(&["INFO"]).await?.text();
        Ok(text
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect())
    }
    pub(crate) async fn info_u64(&mut self, key: &str) -> u64 {
        self.info()
            .await
            .unwrap()
            .get(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("INFO field {key}"))
    }
    /// poll INFO until `key` satisfies `pred` (bounded: panics after 10 s instead of hanging)
    pub(crate) async fn wait_info(&mut self, key: &str, pred: impl Fn(u64) -> bool) -> u64 {
        for _ in 0..1000 {
            let v = self.info_u64(key).await;
            if pred(v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("INFO {key} never satisfied the condition");
    }
}
