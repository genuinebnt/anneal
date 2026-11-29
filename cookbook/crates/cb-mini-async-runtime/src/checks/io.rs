//! Checks of the reactor: an echo server with 20 clients, and two waiters on one socket.

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::Ordering::*;
use std::task::{Context, Waker};
use std::time::{Duration, Instant};

use crate::checks::{Report, counting_waker, on_wake, poll_with, within};
use crate::combinators::join2;
use crate::context::{enter, spawn};
use crate::multi_thread::Runtime;
use crate::net::{TcpListener, TcpStream};
use crate::reactor::{IoState, Waiter, poll_io};

pub(crate) async fn echo_conn(s: TcpStream) -> io::Result<u64> {
    let mut buf = vec![0u8; 16 * 1024];
    let mut total = 0u64;
    loop {
        let n = s.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        s.write_all(&buf[..n]).await?;
        total += n as u64;
    }
    s.shutdown_write()?;
    Ok(total)
}
pub(crate) fn payload(id: usize, n: usize) -> Vec<u8> {
    (0..n).map(|j| ((j * 7 + id) % 251) as u8).collect()
}
pub(crate) async fn echo_client(addr: SocketAddr, id: usize, n: usize) -> io::Result<u64> {
    let s = TcpStream::connect(addr).await?;
    let (w, r) = (s.clone(), s);
    let data = payload(id, n);
    // write and read concurrently on one task: otherwise 2 full socket buffers would deadlock (join2 at work)
    let writer = async move {
        w.write_all(&data).await?;
        w.shutdown_write()
    };
    let reader = async move {
        let mut got = vec![0u8; n];
        r.read_exact(&mut got).await?;
        Ok::<_, io::Error>(got)
    };
    let (wr, rd) = join2(writer, reader).await;
    wr?;
    assert!(rd? == payload(id, n), "client {id}: echoed bytes differ");
    Ok(n as u64)
}
pub fn t_echo(rep: &mut Report) {
    let rt = Runtime::new(4);
    let t0 = Instant::now();
    let (srv_bytes, cli_bytes, addr) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = spawn(async move {
            let mut hs = Vec::new();
            for _ in 0..20 {
                let (s, _) = listener.accept().await.unwrap();
                hs.push(spawn(echo_conn(s)));
            }
            let mut t = 0;
            for h in hs {
                t += h.await.unwrap().unwrap();
            }
            t
        });
        let clients: Vec<_> = (0..20)
            .map(|i| spawn(echo_client(addr, i, 100_000 + i * 1000)))
            .collect();
        let mut c = 0;
        for h in clients {
            c += h.await.unwrap().unwrap();
        }
        (server.await.unwrap(), c, addr)
    });
    let expect: u64 = (0..20u64).map(|i| 100_000 + i * 1000).sum();
    assert_eq!((srv_bytes, cli_bytes), (expect, expect));
    let ev = rt.reactor.events_seen.load(Relaxed);
    assert!(ev > 0);
    rep.add(
        "echo server (mio)",
        format!(
            "20 clients on {addr}, {} KB echoed intact, {ev} reactor events, {:.0} ms",
            expect / 1000,
            t0.elapsed().as_secs_f64() * 1e3
        ),
    );
}

pub fn t_two_waiters(rep: &mut Report) {
    within("two acceptors", || {
        let rt = Runtime::new(1);
        let _g = enter(&rt.handle);
        let listener = TcpListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let wakers: Vec<Waker> = (0..2)
            .map(|i| {
                let tx = tx.clone();
                on_wake(move || {
                    let _ = tx.send(i);
                })
            })
            .collect();
        let mut first = Box::pin(listener.accept());
        let mut second = Box::pin(listener.accept());
        assert!(poll_with(&mut first, &wakers[0]).is_pending());
        assert!(poll_with(&mut second, &wakers[1]).is_pending());
        let _client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut woken = [false; 2];
        while woken != [true; 2] {
            let i = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("an acceptor was forgotten: not every waiter was woken");
            woken[i] = true;
        }
    });
    // each waiter has one entry, however often it is polled, and cancelling removes it
    let st = IoState::default();
    let (a_woken, a) = counting_waker();
    let (b_woken, b) = counting_waker();
    let would_block = || Err::<(), _>(io::Error::from(io::ErrorKind::WouldBlock));
    let mut first = Waiter::new(&st.read);
    let mut second = Waiter::new(&st.read);
    for _ in 0..3 {
        assert!(poll_io(&mut first, &mut Context::from_waker(&a), would_block).is_pending());
        assert!(poll_io(&mut second, &mut Context::from_waker(&b), would_block).is_pending());
    }
    assert_eq!(st.read.waiters.lock().list.len(), 2);
    drop(second);
    assert_eq!(
        st.read.waiters.lock().list.len(),
        1,
        "a cancelled waiter stayed"
    );
    st.read.ready();
    assert_eq!((a_woken.load(SeqCst), b_woken.load(SeqCst)), (1, 0));
    rep.add(
        "two waiters, one socket",
        "both acceptors woken; a cancelled wait leaves no entry".into(),
    );
}
