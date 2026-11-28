//! `TcpListener` and `TcpStream` on mio sockets. Every call goes through `poll_io`: try, register, check again.
//! `write_all` is NOT cancel safe: dropping it mid-way leaves a prefix written.

use std::future::poll_fn;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::Arc;

use crate::context::current;
use crate::reactor::{Io, Reactor, Waiter, poll_io};

pub struct TcpListener {
    io: Io<mio::net::TcpListener>,
}
#[derive(Clone)]
pub struct TcpStream {
    io: Arc<Io<mio::net::TcpStream>>,
}
pub(crate) fn reactor() -> Arc<Reactor> {
    current().reactor.expect("runtime has no reactor")
}
impl TcpListener {
    pub fn bind(addr: SocketAddr) -> io::Result<TcpListener> {
        let l = mio::net::TcpListener::bind(addr)?;
        Ok(TcpListener {
            io: reactor().register(l)?,
        })
    }
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.io.src.local_addr()
    }
    pub async fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let mut waiter = Waiter::new(&self.io.st.read);
        let (s, a) = poll_fn(|cx| poll_io(&mut waiter, cx, || self.io.src.accept())).await?;
        Ok((
            TcpStream {
                io: Arc::new(reactor().register(s)?),
            },
            a,
        ))
    }
}
impl TcpStream {
    pub async fn connect(addr: SocketAddr) -> io::Result<TcpStream> {
        let s = mio::net::TcpStream::connect(addr)?;
        let io = reactor().register(s)?;
        let mut waiter = Waiter::new(&io.st.write);
        poll_fn(|cx| {
            poll_io(&mut waiter, cx, || {
                if let Some(e) = io.src.take_error()? {
                    return Err(e);
                }
                match io.src.peer_addr() {
                    Ok(_) => Ok(()),
                    Err(e) if e.kind() == io::ErrorKind::NotConnected => {
                        Err(io::ErrorKind::WouldBlock.into())
                    }
                    Err(e) => Err(e),
                }
            })
        })
        .await?;
        drop(waiter);
        Ok(TcpStream { io: Arc::new(io) })
    }
    pub async fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut waiter = Waiter::new(&self.io.st.read);
        poll_fn(|cx| poll_io(&mut waiter, cx, || (&self.io.src).read(buf))).await
    }
    pub async fn read_exact(&self, buf: &mut [u8]) -> io::Result<()> {
        let mut off = 0;
        while off < buf.len() {
            match self.read(&mut buf[off..]).await? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => off += n,
            }
        }
        Ok(())
    }
    pub async fn write_all(&self, buf: &[u8]) -> io::Result<()> {
        let mut off = 0;
        while off < buf.len() {
            // NOT cancel safe: dropping mid-way leaves a prefix written
            let mut waiter = Waiter::new(&self.io.st.write);
            off += poll_fn(|cx| poll_io(&mut waiter, cx, || (&self.io.src).write(&buf[off..])))
                .await?;
        }
        Ok(())
    }
    pub fn shutdown_write(&self) -> io::Result<()> {
        self.io.src.shutdown(Shutdown::Write)
    }
}
