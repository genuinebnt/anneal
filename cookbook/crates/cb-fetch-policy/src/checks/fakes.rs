//! What the checks run on: a resolver that gives scripted answers and counts the questions, and servers on this
//! machine that answer every request with fixed bytes, a slow drip or nothing at all, and count their connections.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::dns::{Name, Resolve, Resolving};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::addresses::Lookup;
use crate::policy::{Origin, Policy};

/// Gives the scripted answers in order and repeats the last one. It never touches the network.
pub(crate) struct Scripted {
    host: &'static str,
    answers: Mutex<VecDeque<Vec<IpAddr>>>,
    pub(crate) asked: AtomicUsize,
}

impl Scripted {
    pub(crate) fn new(host: &'static str, answers: &[&[&str]]) -> Arc<Scripted> {
        let parse = |list: &&[&str]| list.iter().map(|s| s.parse().unwrap()).collect();
        Arc::new(Scripted {
            host,
            answers: Mutex::new(answers.iter().map(parse).collect()),
            asked: AtomicUsize::new(0),
        })
    }
    fn answer(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        if host != self.host {
            return Err(std::io::Error::other("unknown name"));
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.answers.lock().unwrap();
        let next = if answers.len() > 1 {
            answers.pop_front()
        } else {
            answers.front().cloned()
        };
        Ok(next.unwrap_or_default())
    }
}

impl Lookup for Scripted {
    async fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        self.answer(host)
    }
}

pub(crate) struct AsReqwest(pub(crate) Arc<Scripted>);
impl Resolve for AsReqwest {
    fn resolve(&self, name: Name) -> Resolving {
        let found = self.0.answer(name.as_str());
        Box::pin(async move {
            let addresses = found?.into_iter().map(|ip| SocketAddr::new(ip, 0));
            Ok(Box::new(addresses) as Box<dyn Iterator<Item = SocketAddr> + Send>)
        })
    }
}

#[derive(Clone)]
pub(crate) enum Reply {
    Bytes(Vec<u8>),
    /// sends the head, then one byte every 20 ms for ever
    Drip,
    Silent,
}

pub(crate) struct Server {
    pub(crate) address: SocketAddr,
    pub(crate) hits: Arc<AtomicUsize>,
}

pub(crate) async fn serve_on(listener: TcpListener, reply: Reply) -> Server {
    let address = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            counted.fetch_add(1, Ordering::SeqCst);
            let reply = reply.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut buffer).await {
                        Ok(n) if n > 0 && request.len() < 16 * 1024 => {
                            request.extend_from_slice(&buffer[..n])
                        }
                        _ => return,
                    }
                }
                match reply {
                    Reply::Bytes(bytes) => {
                        let _ = socket.write_all(&bytes).await;
                    }
                    Reply::Drip => {
                        let _ = socket
                            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                            .await;
                        while socket.write_all(b"x").await.is_ok() {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    }
                    Reply::Silent => tokio::time::sleep(Duration::from_secs(60)).await,
                }
                let _ = socket.shutdown().await;
            });
        }
    });
    Server { address, hits }
}

pub(crate) async fn serve(reply: Reply) -> Server {
    serve_on(TcpListener::bind("127.0.0.1:0").await.unwrap(), reply).await
}

pub(crate) fn response(status: &str, headers: &str, body: &str) -> Reply {
    let length = body.len();
    Reply::Bytes(format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}").into_bytes())
}

/// Tests only: lets 127.0.0.1 stand for "a public address", so a local server can play a public one.
fn test_only_ipv4_loopback(ip: IpAddr) -> bool {
    ip == IpAddr::V4(Ipv4Addr::LOCALHOST)
}

pub(crate) fn origin(host: &str, port: u16) -> Origin {
    Origin {
        scheme: "http",
        host: host.to_string(),
        port,
    }
}

pub(crate) fn test_policy(allowed: Vec<Origin>) -> Policy {
    Policy {
        allowed,
        address_ok: test_only_ipv4_loopback,
        max_redirects: 3,
        max_bytes: 1000,
        deadline: Duration::from_secs(5),
    }
}
