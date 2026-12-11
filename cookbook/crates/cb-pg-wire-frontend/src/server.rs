//! A TCP server: one thread per connection, and one engine thread that owns the database so that statements from every
//! connection run one at a time (the tiny engine is single threaded and not `Send`).

use crate::engine::*;
use crate::session::*;
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

type Job = (String, Sender<Result<Reply, DbError>>);

/// An engine handle that a connection thread holds: it ships each statement to the engine thread and waits for the answer.
#[derive(Clone)]
struct Remote(Sender<Job>);

impl Engine for Remote {
    fn run(&mut self, sql: &str) -> Result<Reply, DbError> {
        let (tx, rx) = mpsc::channel();
        self.0.send((sql.to_string(), tx)).map_err(|_| DbError { code: "57P01", message: "the database is shutting down".into() })?;
        rx.recv().unwrap_or_else(|_| Err(DbError { code: "57P01", message: "the database is shutting down".into() }))
    }
}

pub struct Server {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Listen on `bind` (use port 0 for any free port) and start serving.
    pub fn start(bind: &str, opts: Options) -> io::Result<Server> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let (jobs_tx, jobs_rx) = mpsc::channel::<Job>();
        thread::spawn(move || {
            let mut engine = SqlEngine::default();
            while let Ok((sql, reply)) = jobs_rx.recv() {
                let _ = reply.send(engine.run(&sql));
            }
        });
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let accept = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut sock, _)) => {
                        let (tx, opts) = (jobs_tx.clone(), opts.clone());
                        thread::spawn(move || {
                            let _ = sock.set_nonblocking(false);
                            let mut engine = Remote(tx);
                            let mut reader = match sock.try_clone() {
                                Ok(r) => r,
                                Err(_) => return,
                            };
                            let mut duplex = Duplex { r: &mut reader, w: &mut sock };
                            let _ = Session::new(&mut duplex, &mut engine, opts).run();
                        });
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(20)),
                    Err(_) => break,
                }
            }
        });
        Ok(Server { addr, stop, accept: Some(accept) })
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
    }
}

/// Two halves of one socket presented as a single `Read + Write`.
struct Duplex<'a> {
    r: &'a mut TcpStream,
    w: &'a mut TcpStream,
}
impl io::Read for Duplex<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.r.read(buf)
    }
}
impl io::Write for Duplex<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.w.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}
