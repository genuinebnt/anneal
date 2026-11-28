//! Helpers the checks share: frame builders, a temporary folder, an in-memory server on a manual clock,
//! redis-cli style rendering, and a fingerprint of the whole database.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::client::Client;
use crate::clock::ManualClock;
use crate::config::Config;
use crate::protocol::Frame;
use crate::server::{Server, start};

pub(crate) fn b(s: &str) -> Frame {
    Frame::bulk(s)
}
pub(crate) fn n(v: i64) -> Frame {
    Frame::Int(v)
}
pub(crate) fn arr(items: &[&str]) -> Frame {
    Frame::Array(items.iter().map(|s| b(s)).collect())
}
pub(crate) fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

pub(crate) struct TempDir(PathBuf);
impl TempDir {
    pub(crate) fn new(tag: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("mini_redis_{}_{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    pub(crate) fn join(&self, f: &str) -> PathBuf {
        self.0.join(f)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A plain in-memory server on a controllable clock (no timers, no persistence): the workhorse of the tests.
pub(crate) async fn mem_server() -> (Server, Arc<ManualClock>) {
    let clock = ManualClock::new(1_000_000);
    let cfg = Config {
        active_expire_every: None,
        ..Config::default()
    };
    (start(cfg, clock.clone()).await.unwrap(), clock)
}

/// redis-cli style rendering for the sample session.
pub(crate) fn render(f: &Frame, indent: usize) -> String {
    match f {
        Frame::Simple(s) => s.clone(),
        Frame::Error(e) => format!("(error) {e}"),
        Frame::Int(v) => format!("(integer) {v}"),
        Frame::Bulk(x) => format!("{:?}", String::from_utf8_lossy(x)),
        Frame::Null | Frame::NullArray => "(nil)".into(),
        Frame::Array(v) if v.is_empty() => "(empty array)".into(),
        Frame::Array(v) => v
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let pre = format!("{}) ", i + 1);
                let pad = if i == 0 {
                    String::new()
                } else {
                    " ".repeat(indent)
                };
                format!("{pad}{pre}{}", render(x, indent + pre.len()))
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Canonical fingerprint of the whole database, read back through the public protocol.
pub(crate) async fn dump_all(c: &mut Client) -> Vec<String> {
    let Frame::Array(keys) = c.cmd(&["KEYS", "*"]).await.unwrap() else {
        panic!("KEYS")
    };
    let mut out = vec![];
    for k in keys.iter().map(|k| k.text()) {
        let ty = c.cmd(&["TYPE", &k]).await.unwrap().text();
        let val = match ty.as_str() {
            "string" => c.cmd(&["GET", &k]).await,
            "list" => c.cmd(&["LRANGE", &k, "0", "-1"]).await,
            "hash" => c.cmd(&["HGETALL", &k]).await,
            "set" => c.cmd(&["SMEMBERS", &k]).await,
            _ => c.cmd(&["ZRANGE", &k, "0", "-1", "WITHSCORES"]).await,
        }
        .unwrap();
        let ttl = c.cmd(&["PTTL", &k]).await.unwrap().text();
        out.push(format!(
            "{k} {ty} {} ttl={ttl}",
            render(&val, 0).replace('\n', " ")
        ));
    }
    out
}
