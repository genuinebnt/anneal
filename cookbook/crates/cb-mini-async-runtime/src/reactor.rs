//! The IO reactor: one thread in mio's `Poll`, and a waiting list for each socket's read and write side.
//!
//! mio is edge-triggered: it reports readiness once per change. So the reactor bumps an epoch and wakes every waiter,
//! and an operation always TRIES the syscall first (`poll_io`). Only on `WouldBlock` does it register its waker, and
//! then it checks the epoch again, in case an edge arrived in between.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::task::{Context, Poll, Waker};

use mio::{Events, Interest, Token};
use parking_lot::Mutex;

const WAKE_TOKEN: Token = Token(0);
#[derive(Default)]
pub(crate) struct Waiters {
    next_id: u64,
    pub(crate) list: Vec<(u64, Waker)>,
}
/// Reading or writing: how many readiness edges there have been, and who waits for the next one.
#[derive(Default)]
pub(crate) struct Direction {
    epoch: AtomicU64,
    pub(crate) waiters: Mutex<Waiters>,
}
impl Direction {
    /// An edge arrived. Wake everyone: each tries its operation, and whoever gets nothing registers again.
    pub(crate) fn ready(&self) {
        self.epoch.fetch_add(1, SeqCst); // bump BEFORE taking the wakers (see poll_io)
        let woken = std::mem::take(&mut self.waiters.lock().list);
        for (_, waker) in woken {
            waker.wake();
        }
    }
}
/// One operation's place among the waiters of a direction. Dropping the operation's future takes it out again.
pub(crate) struct Waiter<'a> {
    dir: &'a Direction,
    id: Option<u64>,
}
impl<'a> Waiter<'a> {
    pub(crate) fn new(dir: &'a Direction) -> Self {
        Waiter { dir, id: None }
    }
    fn register(&mut self, waker: &Waker) {
        let mut g = self.dir.waiters.lock();
        let id = match self.id {
            Some(id) => id,
            None => {
                g.next_id += 1;
                *self.id.insert(g.next_id)
            }
        };
        let old = match g.list.iter_mut().find(|entry| entry.0 == id) {
            Some(entry) => Some(std::mem::replace(&mut entry.1, waker.clone())),
            None => {
                g.list.push((id, waker.clone()));
                None
            }
        };
        drop(g);
        drop(old);
    }
}
impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            let removed = {
                let mut g = self.dir.waiters.lock();
                let at = g.list.iter().position(|entry| entry.0 == id);
                at.map(|at| g.list.swap_remove(at))
            };
            drop(removed);
        }
    }
}
#[derive(Default)]
pub(crate) struct IoState {
    token: usize,
    pub(crate) read: Direction,
    pub(crate) write: Direction,
}
pub(crate) struct Reactor {
    registry: mio::Registry,
    next_token: AtomicUsize,
    sources: Mutex<HashMap<usize, Arc<IoState>>>,
    pub(crate) waker: mio::Waker,
    pub(crate) shutdown: AtomicBool,
    pub(crate) events_seen: AtomicU64,
}
impl Reactor {
    pub(crate) fn new() -> io::Result<(Arc<Reactor>, mio::Poll)> {
        let poll = mio::Poll::new()?;
        let r = Reactor {
            registry: poll.registry().try_clone()?,
            next_token: AtomicUsize::new(1),
            sources: Mutex::new(HashMap::new()),
            waker: mio::Waker::new(poll.registry(), WAKE_TOKEN)?,
            shutdown: AtomicBool::new(false),
            events_seen: AtomicU64::new(0),
        };
        Ok((Arc::new(r), poll))
    }
    pub(crate) fn register<S: mio::event::Source>(
        self: &Arc<Self>,
        mut src: S,
    ) -> io::Result<Io<S>> {
        let token = self.next_token.fetch_add(1, Relaxed);
        let st = Arc::new(IoState {
            token,
            ..IoState::default()
        });
        // listed before it is registered, so that the first event cannot miss it
        self.sources.lock().insert(token, st.clone());
        let interest = Interest::READABLE | Interest::WRITABLE;
        if let Err(e) = self.registry.register(&mut src, Token(token), interest) {
            self.sources.lock().remove(&token);
            return Err(e);
        }
        Ok(Io {
            src,
            st,
            reactor: self.clone(),
        })
    }
    pub(crate) fn run(&self, mut poll: mio::Poll) {
        let mut events = Events::with_capacity(256);
        loop {
            match poll.poll(&mut events, None) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("poll: {e}"),
            }
            if self.shutdown.load(SeqCst) {
                return;
            }
            for ev in events.iter() {
                if ev.token() == WAKE_TOKEN {
                    continue;
                }
                self.events_seen.fetch_add(1, Relaxed);
                let st = self.sources.lock().get(&ev.token().0).cloned();
                let Some(st) = st else { continue };
                if ev.is_readable() || ev.is_read_closed() || ev.is_error() {
                    st.read.ready();
                }
                if ev.is_writable() || ev.is_write_closed() || ev.is_error() {
                    st.write.ready();
                }
            }
        }
    }
}
pub(crate) struct Io<S: mio::event::Source> {
    pub(crate) src: S,
    pub(crate) st: Arc<IoState>,
    reactor: Arc<Reactor>,
}
impl<S: mio::event::Source> Drop for Io<S> {
    fn drop(&mut self) {
        let _ = self.reactor.registry.deregister(&mut self.src);
        self.reactor.sources.lock().remove(&self.st.token);
    }
}
/// The edge-triggered recipe: (1) remember the epoch, (2) TRY the operation, (3) on WouldBlock publish the waker, (4) if the
/// epoch moved in the meantime an edge was delivered after our syscall: retry instead of sleeping on a missed event.
pub(crate) fn poll_io<R>(
    waiter: &mut Waiter<'_>,
    cx: &mut Context<'_>,
    mut f: impl FnMut() -> io::Result<R>,
) -> Poll<io::Result<R>> {
    loop {
        let e = waiter.dir.epoch.load(SeqCst);
        match f() {
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                waiter.register(cx.waker());
                if waiter.dir.epoch.load(SeqCst) != e {
                    continue;
                }
                return Poll::Pending;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            other => return Poll::Ready(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_during_the_syscall_means_try_again_not_sleep() {
        let dir = Direction::default();
        let mut waiter = Waiter::new(&dir);
        let mut calls = 0;
        let got = poll_io(&mut waiter, &mut Context::from_waker(Waker::noop()), || {
            calls += 1;
            if calls == 1 {
                dir.ready(); // the reactor reports readiness after our syscall saw WouldBlock
                Err(io::ErrorKind::WouldBlock.into())
            } else {
                Ok(7)
            }
        });
        assert!(
            matches!(got, Poll::Ready(Ok(7))),
            "the epoch moved, so poll_io must retry"
        );
        assert_eq!(calls, 2);
    }

    #[test]
    fn a_waiter_polled_again_keeps_one_entry() {
        let dir = Direction::default();
        let mut waiter = Waiter::new(&dir);
        for _ in 0..3 {
            waiter.register(Waker::noop());
        }
        assert_eq!(dir.waiters.lock().list.len(), 1);
        drop(waiter);
        assert!(
            dir.waiters.lock().list.is_empty(),
            "dropping the operation removes its entry"
        );
    }
}
