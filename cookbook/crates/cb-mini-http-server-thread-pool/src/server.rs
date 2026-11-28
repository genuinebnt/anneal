//! The server: an acceptor thread, a FIXED pool of workers fed through a BOUNDED queue, and a `rejector` thread that
//! answers `503 Retry-After` when the queue is full. Or, in `Mode::PerConn`, one thread per connection. Graceful
//! shutdown stops accepting, lets in-flight requests finish, closes idle connections and joins every thread.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::connection::serve_connection;
use crate::metrics::Metrics;
use crate::parser::Limits;
use crate::router::App;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mode {
    Pool,
    PerConn,
}

#[derive(Clone)]
pub(crate) struct Config {
    pub(crate) workers: usize,
    pub(crate) queue_cap: usize,
    pub(crate) idle_timeout: Duration,
    pub(crate) request_timeout: Duration,
    pub(crate) max_requests_per_conn: usize,
    pub(crate) reject_linger: Duration,
    pub(crate) limits: Limits,
    pub(crate) mode: Mode,
}

pub(crate) fn test_cfg() -> Config {
    Config {
        workers: 8,
        queue_cap: 16,
        idle_timeout: Duration::from_secs(5),
        request_timeout: Duration::from_secs(2),
        max_requests_per_conn: 1000,
        reject_linger: Duration::from_millis(500),
        limits: Limits {
            max_request_line: 2048,
            max_header_bytes: 8192,
            max_headers: 64,
            max_body: 64 * 1024,
        },
        mode: Mode::Pool,
    }
}

pub(crate) struct Shared {
    pub(crate) app: App,
    pub(crate) cfg: Config,
    pub(crate) stopping: AtomicBool,
    live: AtomicUsize, // threads of this server that are currently running
}

struct LiveGuard<'a>(&'a AtomicUsize);

impl<'a> LiveGuard<'a> {
    fn new(c: &'a AtomicUsize) -> Self {
        c.fetch_add(1, SeqCst);
        LiveGuard(c)
    }
}

impl Drop for LiveGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

pub(crate) struct Server {
    pub(crate) addr: SocketAddr,
    shared: Arc<Shared>,
    acceptor: Option<JoinHandle<()>>,
    workers: Vec<JoinHandle<()>>,
}

pub(crate) struct ShutdownReport {
    pub(crate) workers_joined: usize,
    pub(crate) elapsed: Duration,
    pub(crate) live_threads: usize,
}

impl Server {
    pub(crate) fn start(cfg: Config, app: App) -> io::Result<Server> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            app,
            cfg: cfg.clone(),
            stopping: AtomicBool::new(false),
            live: AtomicUsize::new(0),
        });
        let (tx, rx) = sync_channel::<TcpStream>(cfg.queue_cap);
        let rx = Arc::new(Mutex::new(rx));
        let mut workers = Vec::new();
        if cfg.mode == Mode::Pool {
            for i in 0..cfg.workers {
                let (sh, rx) = (shared.clone(), rx.clone());
                workers.push(
                    thread::Builder::new()
                        .name(format!("worker-{i}"))
                        .spawn(move || worker_loop(sh, rx))?,
                );
            }
        }
        let sh = shared.clone();
        let acceptor = thread::Builder::new()
            .name("acceptor".into())
            .spawn(move || acceptor_loop(listener, sh, tx))?;
        Ok(Server {
            addr,
            shared,
            acceptor: Some(acceptor),
            workers,
        })
    }

    pub(crate) fn metrics(&self) -> &Metrics {
        &self.shared.app.metrics
    }

    /// Stop accepting, finish in-flight requests, close idle connections, join every thread.
    pub(crate) fn shutdown(mut self) -> ShutdownReport {
        let t = Instant::now();
        self.shared.stopping.store(true, SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1)); // wakes the blocked accept()
        self.acceptor
            .take()
            .expect("acceptor")
            .join()
            .expect("acceptor thread panicked");
        let n = self.workers.len();
        for w in self.workers.drain(..) {
            w.join().expect("worker thread panicked");
        }
        ShutdownReport {
            workers_joined: n,
            elapsed: t.elapsed(),
            live_threads: self.shared.live.load(SeqCst),
        }
    }
}

fn acceptor_loop(listener: TcpListener, sh: Arc<Shared>, tx: SyncSender<TcpStream>) {
    let _live = LiveGuard::new(&sh.live);
    let m = &sh.app.metrics;
    let mut conn_threads: Vec<JoinHandle<()>> = Vec::new();
    let mut n = 0u64;
    let (refused_tx, refused_rx) = sync_channel::<TcpStream>(MAX_REFUSED_OPEN);
    let (sh2, linger) = (sh.clone(), sh.cfg.reject_linger);
    let rejector = thread::Builder::new()
        .name("rejector".into())
        .spawn(move || {
            let _live = LiveGuard::new(&sh2.live);
            reject_loop(refused_rx, linger);
        })
        .expect("spawn rejector");
    loop {
        let stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(_) if sh.stopping.load(SeqCst) => break,
            Err(_) => {
                thread::sleep(Duration::from_millis(2)); // e.g. EMFILE: do not spin
                continue;
            }
        };
        if sh.stopping.load(SeqCst) {
            break; // the wake-up connection (or a late client): dropped, not served
        }
        m.accepted.fetch_add(1, SeqCst);
        let _ = stream.set_nonblocking(false); // BSD/macOS accepted sockets can inherit O_NONBLOCK
        let _ = stream.set_nodelay(true);
        match sh.cfg.mode {
            Mode::Pool => {
                m.queued.fetch_add(1, SeqCst);
                match tx.try_send(stream) {
                    Ok(()) => {}
                    Err(TrySendError::Full(s)) => {
                        m.queued.fetch_sub(1, SeqCst);
                        m.rejected.fetch_add(1, SeqCst);
                        m.count_response(503);
                        if let Some(s) = reject_503(s) {
                            let _ = refused_tx.try_send(s); // rejector far behind: drop the socket now
                        }
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        m.queued.fetch_sub(1, SeqCst);
                    }
                }
            }
            Mode::PerConn => {
                n += 1;
                let sh2 = sh.clone();
                if let Ok(h) = thread::Builder::new()
                    .name(format!("conn-{n}"))
                    .spawn(move || {
                        let _live = LiveGuard::new(&sh2.live);
                        let _ = catch_unwind(AssertUnwindSafe(|| serve_connection(&sh2, stream)));
                    })
                {
                    conn_threads.push(h);
                }
                if conn_threads.len() > 256 {
                    conn_threads.retain(|h| !h.is_finished());
                }
            }
        }
    }
    drop(listener); // refuse new connections now, not after the waits below
    drop(tx); // workers drain the queue, then see Disconnected and exit
    drop(refused_tx);
    for h in conn_threads {
        let _ = h.join();
    }
    let _ = rejector.join();
}

/// Load shedding: tell the client to come back later instead of letting it wait in an ever-growing queue.
/// Runs on the acceptor, so it never waits for the client; the socket then goes to `reject_loop` to be closed.
fn reject_503(mut s: TcpStream) -> Option<TcpStream> {
    let _ = s.set_write_timeout(Some(Duration::from_millis(200)));
    let body = "503 Service Unavailable: server busy, retry shortly\n";
    let msg = format!(
        "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nConnection: close\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(msg.as_bytes()).ok()?;
    s.shutdown(Shutdown::Write).ok()?;
    s.set_nonblocking(true).ok()?;
    Some(s)
}

/// Most refused sockets held open at once; beyond it the oldest is dropped early.
const MAX_REFUSED_OPEN: usize = 64;

/// One thread closes all refused sockets. Closing while input is unread, or before late input arrives, sends RST,
/// which can destroy the 503. So each socket is read (without blocking) until the client closes, or for `linger`.
fn reject_loop(rx: Receiver<TcpStream>, linger: Duration) {
    let mut open: VecDeque<(TcpStream, Instant, usize)> = VecDeque::new();
    let mut sink = [0u8; 4096];
    let mut accepting = true;
    while accepting || !open.is_empty() {
        let next = if open.is_empty() {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_millis(5))
        };
        match next {
            Ok(s) => {
                if open.len() == MAX_REFUSED_OPEN {
                    open.pop_front();
                }
                open.push_back((s, Instant::now(), 0));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                accepting = false;
                thread::sleep(Duration::from_millis(5)); // recv no longer waits: do not spin while the rest close
            }
        }
        open.retain_mut(|(s, since, total)| {
            let alive = match s.read(&mut sink) {
                Ok(0) => false, // the client closed: nothing can be lost now
                Ok(n) => {
                    *total += n;
                    *total <= 64 * 1024
                }
                Err(e) => matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
            };
            alive && since.elapsed() < linger
        });
    }
}

fn worker_loop(sh: Arc<Shared>, rx: Arc<Mutex<Receiver<TcpStream>>>) {
    let _live = LiveGuard::new(&sh.live);
    loop {
        let job = rx.lock().unwrap().recv(); // idle workers queue on the mutex; the guard is a temporary
        let Ok(stream) = job else { break };
        sh.app.metrics.queued.fetch_sub(1, SeqCst);
        if catch_unwind(AssertUnwindSafe(|| serve_connection(&sh, stream))).is_err() {
            sh.app.metrics.worker_panics.fetch_add(1, SeqCst); // second line of defence: the worker lives on
        }
    }
}
