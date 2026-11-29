//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all in order and
//! prints every `[ok]` line. Each check prints its line and panics if it fails.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use crate::app::Ctl;
use crate::client::Client;
use crate::parser::{Limits, Parsed, parse_request};

// The checks, one module per area. The [n] numbers give the order the binary runs them in.
mod building_blocks; // [0] the parts on their own
mod connections; // [8] keep-alive and timeouts, [11] graceful shutdown
mod load; // [12] three servers under load
mod main_server; // [1] to [7] on one server
mod overload; // [9] saturation, [10] a panicking handler

pub use building_blocks::building_blocks;
pub use connections::{graceful_shutdown, keep_alive};
pub use load::load_comparison;
pub use main_server::main_server;
pub use overload::{handler_panic, saturation};

/// What the server checks share: a small static site in a fresh temporary folder (removed again on drop), and the
/// app's test controls, with the receiver that hears when `/slow` has started.
pub struct Fixture {
    base: PathBuf,
    public: PathBuf,
    ctl: Arc<Ctl>,
    slow_rx: mpsc::Receiver<()>,
}

impl Fixture {
    pub fn new() -> Fixture {
        let (base, public) = make_site();
        let (ctl, slow_rx) = new_ctl();
        Fixture {
            base,
            public,
            ctl,
            slow_rx,
        }
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Intentional handler panics would print noisy backtraces from worker threads, so a panic on a `worker-` or `conn-`
/// thread is reported in one line. Every other panic goes to the default hook.
pub fn quiet_handler_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let name = thread::current().name().unwrap_or("").to_string();
        if name.starts_with("worker-") || name.starts_with("conn-") {
            eprintln!("  (caught panic on {name}: {info})");
        } else {
            default_hook(info);
        }
    }));
}

pub(crate) fn check(name: &str, cond: bool) {
    println!("  [{}] {name}", if cond { "ok" } else { "FAIL" });
    assert!(cond, "check failed: {name}");
}

pub(crate) fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// What the parser says about `raw` (200 = one whole request, else the error status), provided no earlier cut of
/// the same bytes said something different: every shorter prefix is Incomplete or already the same refusal.
/// `None` means the answer depends on where the network cut the bytes.
pub(crate) fn verdict_at_every_cut(raw: &[u8], lim: &Limits) -> Option<u16> {
    let whole = match parse_request(raw, lim) {
        Parsed::Done(_, used) if used == raw.len() => 200,
        Parsed::Bad(e) => e.status(),
        _ => return None,
    };
    (0..raw.len())
        .all(|cut| match parse_request(&raw[..cut], lim) {
            Parsed::Incomplete { .. } => true,
            Parsed::Bad(e) => e.status() == whole,
            Parsed::Done(..) => false,
        })
        .then_some(whole)
}

/// Sends one byte about every 10 ms, collecting whatever arrives, until `done` is true. The 5 s cap is many times
/// longer than any server timeout involved, so it is reached only when the server never acts.
pub(crate) fn drip_until(c: &mut Client, got: &mut Vec<u8>, done: impl Fn(&[u8]) -> bool) -> bool {
    c.s.set_nonblocking(true).unwrap();
    let began = Instant::now();
    let mut tmp = [0u8; 512];
    while began.elapsed() < Duration::from_secs(5) {
        if done(got) {
            return true;
        }
        let _ = c.s.write(b"a"); // fails once the server has gone, which is fine
        thread::sleep(Duration::from_millis(10));
        if let Ok(n) = c.s.read(&mut tmp) {
            got.extend_from_slice(&tmp[..n]);
        }
    }
    false
}

/// The body is itself a request. A server that skips the odd header sees an empty body and then answers the
/// "next request". The one right answer is a single 400 and a closed connection.
pub(crate) fn check_no_smuggling(server: &str, addr: SocketAddr) {
    let hidden = "GET /hello HTTP/1.1\r\nHost: t\r\n\r\n";
    let raw = format!(
        "POST /upload HTTP/1.1\r\nHost: t\r\nContent-Length\u{a0}: {}\r\n\r\n{hidden}",
        hidden.len()
    );
    let mut c = Client::connect(addr);
    c.send(raw.as_bytes());
    let r = c.read_response(false).expect("a reply");
    check(
        &format!("{server}: a disguised Content-Length gets one 400 and a closed connection"),
        r.status == 400 && c.closed_by_peer() && c.buf.is_empty(),
    );
}

fn make_site() -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("mini_http_{}_{nanos}", std::process::id()));
    let public = base.join("public");
    fs::create_dir_all(public.join("sub")).unwrap();
    fs::write(public.join("index.txt"), "hello from a static file\n").unwrap();
    fs::write(public.join("sub/nested.txt"), "nested\n").unwrap();
    let big: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    fs::write(public.join("big.bin"), &big).unwrap();
    fs::write(base.join("secret.txt"), "TOP SECRET OUTSIDE THE ROOT\n").unwrap();
    std::os::unix::fs::symlink(base.join("secret.txt"), public.join("escape.txt")).unwrap();
    (base, public)
}

pub(crate) fn new_ctl() -> (Arc<Ctl>, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(Ctl::new(tx)), rx)
}
