//! Many connections from one thread: `epoll`, against a thread per connection.
//!
//! A blocking `read` on one socket cannot also watch another. The classic answer is a thread per connection, which costs a
//! stack and a context switch per wake-up. The alternative is readiness notification: one thread hands the kernel a set of
//! sockets, asks `epoll_wait` which are ready, reads and writes those, and asks again. When many sockets are ready at once, a
//! single `epoll_wait` returns all of them, so the cost of the notification is shared.
//!
//! [`EpollServer`] echoes every byte it reads. It counts its `epoll_wait` calls and the events they returned, so
//! "events per call" is a measured number. [`ThreadServer`] echoes with a thread per connection and counts its reads.
//!
//! The client is a single thread that sends one message on each connection and then reads each echo, round after round, and
//! checks every echoed message against what it sent.

use crate::sys::{self, EpollEvent, EPOLLIN, EPOLL_CTL_ADD};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

#[derive(Default)]
pub struct Counters {
    pub waits: AtomicU64,
    pub events: AtomicU64,
    pub reads: AtomicU64,
    pub writes: AtomicU64,
}

pub struct EpollServer {
    pub addr: std::net::SocketAddr,
    pub counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl EpollServer {
    pub fn start() -> EpollServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let (counters, stop) = (Arc::new(Counters::default()), Arc::new(AtomicBool::new(false)));
        let (c, s) = (counters.clone(), stop.clone());
        let thread = std::thread::spawn(move || serve_epoll(listener, c, s));
        EpollServer { addr, counters, stop, thread: Some(thread) }
    }
}

impl Drop for EpollServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

const LISTENER: u64 = u64::MAX;

fn serve_epoll(listener: TcpListener, c: Arc<Counters>, stop: Arc<AtomicBool>) {
    // SAFETY: plain system calls on descriptors this function owns; every result is checked.
    let ep = unsafe { sys::epoll_create1(0) };
    assert!(ep >= 0);
    let mut ev = EpollEvent { events: EPOLLIN, data: LISTENER };
    // SAFETY: `ev` is a valid event and the listener fd is open.
    assert_eq!(unsafe { sys::epoll_ctl(ep, EPOLL_CTL_ADD, listener.as_raw_fd(), &mut ev) }, 0);
    let mut conns: Vec<Option<TcpStream>> = Vec::new();
    let mut events = vec![EpollEvent { events: 0, data: 0 }; 256];
    let mut buf = [0u8; 4096];
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: `events` has room for 256 entries; a 10 ms timeout lets the loop notice `stop`.
        let n = unsafe { sys::epoll_wait(ep, events.as_mut_ptr(), 256, 10) };
        if n <= 0 {
            continue;
        }
        c.waits.fetch_add(1, Ordering::Relaxed);
        c.events.fetch_add(n as u64, Ordering::Relaxed);
        for e in &events[..n as usize] {
            let data = e.data;
            if data == LISTENER {
                while let Ok((s, _)) = listener.accept() {
                    s.set_nonblocking(true).unwrap();
                    s.set_nodelay(true).unwrap();
                    let id = conns.len() as u64;
                    let mut ev = EpollEvent { events: EPOLLIN, data: id };
                    // SAFETY: valid event and an open socket.
                    assert_eq!(unsafe { sys::epoll_ctl(ep, EPOLL_CTL_ADD, s.as_raw_fd(), &mut ev) }, 0);
                    conns.push(Some(s));
                }
                continue;
            }
            let Some(Some(s)) = conns.get_mut(data as usize) else { continue };
            // Level-triggered: read once, and anything left shows up in the next wait.
            match s.read(&mut buf) {
                Ok(0) => conns[data as usize] = None,
                Ok(k) => {
                    c.reads.fetch_add(1, Ordering::Relaxed);
                    s.write_all(&buf[..k]).unwrap();
                    c.writes.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {}
            }
        }
    }
    // SAFETY: `ep` is open and owned here.
    unsafe { sys::close(ep) };
}

pub struct ThreadServer {
    pub addr: std::net::SocketAddr,
    pub counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ThreadServer {
    pub fn start() -> ThreadServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let (counters, stop) = (Arc::new(Counters::default()), Arc::new(AtomicBool::new(false)));
        let (c, s) = (counters.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut handles = Vec::new();
            while !s.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut sock, _)) => {
                        sock.set_nodelay(true).unwrap();
                        sock.set_nonblocking(false).unwrap();
                        let c = c.clone();
                        handles.push(std::thread::spawn(move || {
                            let mut buf = [0u8; 4096];
                            while let Ok(k) = sock.read(&mut buf) {
                                if k == 0 {
                                    break;
                                }
                                c.reads.fetch_add(1, Ordering::Relaxed);
                                if sock.write_all(&buf[..k]).is_err() {
                                    break;
                                }
                                c.writes.fetch_add(1, Ordering::Relaxed);
                            }
                        }));
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
                }
            }
            for h in handles {
                h.join().ok();
            }
        });
        ThreadServer { addr, counters, stop, thread: Some(thread) }
    }
}

impl Drop for ThreadServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

pub struct Run {
    /// Wall ns per message (one message = a send and its echo).
    pub ns_per_msg: f64,
    pub messages: u64,
}

/// `conns` connections, `rounds` rounds of one 64-byte message each, checked on the way back.
pub fn drive(addr: std::net::SocketAddr, conns: usize, rounds: usize) -> Run {
    let mut socks: Vec<TcpStream> = (0..conns)
        .map(|_| {
            let s = TcpStream::connect(addr).unwrap();
            s.set_nodelay(true).unwrap();
            s
        })
        .collect();
    let mut msg = [0u8; 64];
    let mut got = [0u8; 64];
    let t0 = Instant::now();
    for r in 0..rounds {
        for (i, s) in socks.iter_mut().enumerate() {
            msg[..8].copy_from_slice(&(r as u64).to_le_bytes());
            msg[8..16].copy_from_slice(&(i as u64).to_le_bytes());
            s.write_all(&msg).unwrap();
        }
        for (i, s) in socks.iter_mut().enumerate() {
            s.read_exact(&mut got).unwrap();
            assert_eq!(u64::from_le_bytes(got[..8].try_into().unwrap()), r as u64, "round");
            assert_eq!(u64::from_le_bytes(got[8..16].try_into().unwrap()), i as u64, "connection");
        }
    }
    let messages = (conns * rounds) as u64;
    Run { ns_per_msg: t0.elapsed().as_nanos() as f64 / messages as f64, messages }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoll_server_echoes_for_many_connections_and_batches_events() {
        let s = EpollServer::start();
        let r = drive(s.addr, 64, 200);
        assert_eq!(r.messages, 12_800);
        let (waits, events) = (s.counters.waits.load(Ordering::Relaxed), s.counters.events.load(Ordering::Relaxed));
        // Each message is at least one event, and with 64 ready at once a wait returns several.
        assert!(events >= r.messages, "events {events}");
        assert!(events as f64 / waits as f64 > 1.5, "{events} events in {waits} waits");
        assert_eq!(s.counters.reads.load(Ordering::Relaxed), s.counters.writes.load(Ordering::Relaxed));
    }

    #[test]
    fn the_thread_server_echoes_too() {
        let s = ThreadServer::start();
        let r = drive(s.addr, 16, 100);
        assert_eq!(r.messages, 1600);
        assert!(s.counters.reads.load(Ordering::Relaxed) >= 1600);
    }

    #[test]
    fn one_connection_gets_one_event_per_wait() {
        let s = EpollServer::start();
        drive(s.addr, 1, 500);
        let (waits, events) = (s.counters.waits.load(Ordering::Relaxed), s.counters.events.load(Ordering::Relaxed));
        assert!(events as f64 / waits as f64 <= 1.5, "{events} events in {waits} waits");
    }
}
