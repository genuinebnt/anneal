//! Stage 12, the TCP server. One tokio task per connection does only I/O and parsing. It sends every complete
//! command in its buffer to the executor as one message, and writes all the replies in one write.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel as xc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinSet;

use crate::clock::Clock;
use crate::config::Config;
use crate::engine::{Engine, Msg};
use crate::protocol::{Frame, Limits, encode, parse_command};

pub struct Server {
    pub addr: SocketAddr,
    stop: watch::Sender<bool>,
    tx: xc::Sender<Msg>,
    accept: tokio::task::JoinHandle<()>,
    exec: std::thread::JoinHandle<()>,
}

pub async fn start(cfg: Config, clock: Arc<dyn Clock>) -> io::Result<Server> {
    let (tx, rx) = xc::unbounded();
    let engine = Engine::new(cfg.clone(), clock, tx.clone())?; // loads the AOF/RDB before accepting connections
    let exec = std::thread::Builder::new()
        .name("executor".into())
        .spawn(move || engine.run(rx))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let (stop, stop_rx) = watch::channel(false);
    let accept = tokio::spawn(accept_loop(listener, tx.clone(), stop_rx, cfg));
    Ok(Server {
        addr,
        stop,
        tx,
        accept,
        exec,
    })
}

impl Server {
    /// Graceful: stop accepting, close connections, let the executor flush + fsync the AOF, join its thread.
    pub async fn shutdown(self) -> io::Result<()> {
        let _ = self.stop.send(true);
        tokio::time::timeout(Duration::from_secs(8), self.accept)
            .await
            .map_err(|_| io::Error::other("accept drain timed out"))??;
        let (ack, ack_rx) = oneshot::channel();
        let _ = self.tx.send(Msg::Shutdown(ack));
        tokio::time::timeout(Duration::from_secs(5), ack_rx)
            .await
            .map_err(|_| io::Error::other("executor ack timed out"))?
            .map_err(|_| io::Error::other("the executor stopped without saving the log"))?;
        let exec = self.exec;
        tokio::task::spawn_blocking(move || exec.join())
            .await?
            .map_err(|_| io::Error::other("executor panicked"))
    }
}

async fn accept_loop(
    listener: TcpListener,
    tx: xc::Sender<Msg>,
    mut stop: watch::Receiver<bool>,
    cfg: Config,
) {
    let (mut conns, mut next_id) = (JoinSet::new(), 1u64);
    loop {
        tokio::select! {
            r = listener.accept() => {
                let Ok((s, _)) = r else { continue };
                conns.spawn(serve_conn(s, next_id, tx.clone(), stop.clone(), cfg.clone()));
                next_id += 1;
            }
            _ = stop.changed() => break,
            Some(_) = conns.join_next(), if !conns.is_empty() => {}
        }
    }
    drop(listener);
    let drain = async { while conns.join_next().await.is_some() {} };
    if tokio::time::timeout(Duration::from_secs(3), drain)
        .await
        .is_err()
    {
        conns.abort_all();
    }
}

async fn serve_conn(
    stream: TcpStream,
    id: u64,
    tx: xc::Sender<Msg>,
    mut stop: watch::Receiver<bool>,
    cfg: Config,
) {
    let _ = stream.set_nodelay(true);
    let (push_tx, mut push_rx) = mpsc::channel(cfg.push_buffer);
    let kill = Arc::new(Notify::new());
    let _ = tx.send(Msg::Connect {
        id,
        push: push_tx,
        kill: kill.clone(),
    });
    let _ = conn_loop(stream, id, &tx, &mut push_rx, &kill, &mut stop, &cfg.limits).await;
    let _ = tx.send(Msg::Disconnect(id));
}

async fn write_guarded(
    wr: &mut tokio::net::tcp::OwnedWriteHalf,
    out: &[u8],
    kill: &Notify,
) -> io::Result<()> {
    tokio::select! {
        r = wr.write_all(out) => r,
        _ = kill.notified() => Err(io::ErrorKind::ConnectionAborted.into()),
    }
}

/// Per connection: read -> parse every complete command in the buffer (pipelining) -> ONE message to the executor ->
/// write all replies in one `write`. While the executor works (or the client is blocked in BLPOP) we keep buffering
/// input, up to a cap, and keep watching for disconnect.
async fn conn_loop(
    stream: TcpStream,
    id: u64,
    tx: &xc::Sender<Msg>,
    push_rx: &mut mpsc::Receiver<Frame>,
    kill: &Notify,
    stop: &mut watch::Receiver<bool>,
    lim: &Limits,
) -> io::Result<()> {
    const MAX_PENDING: usize = 1 << 20;
    let (mut rd, mut wr) = stream.into_split();
    let mut inbuf: Vec<u8> = Vec::with_capacity(4096);
    loop {
        let (mut cmds, mut used_total, mut bad) = (Vec::new(), 0, None);
        loop {
            match parse_command(&inbuf[used_total..], lim) {
                Ok(Some((args, used))) => {
                    used_total += used;
                    if !args.is_empty() {
                        cmds.push(args);
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    bad = Some(format!("ERR Protocol error: {e}"));
                    break;
                }
            }
        }
        inbuf.drain(..used_total);
        if !cmds.is_empty() {
            let (rtx, mut rrx) = oneshot::channel();
            tx.send(Msg::Req {
                conn: id,
                cmds,
                reply: rtx,
            })
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
            let reply = loop {
                tokio::select! {
                    r = &mut rrx => break r.map_err(|_| io::ErrorKind::BrokenPipe)?,
                    n = rd.read_buf(&mut inbuf), if inbuf.len() < MAX_PENDING => {
                        if n? == 0 { return Ok(()); }
                    }
                    _ = kill.notified() => return Ok(()),
                    _ = stop.changed() => return Ok(()),
                }
            };
            let mut out = Vec::new();
            reply.frames.iter().for_each(|f| encode(f, &mut out));
            write_guarded(&mut wr, &out, kill).await?;
            if reply.close {
                return Ok(());
            }
            continue;
        }
        if let Some(msg) = bad {
            let mut out = Vec::new();
            encode(&Frame::Error(msg), &mut out);
            write_guarded(&mut wr, &out, kill).await?;
            return Ok(()); // a protocol error poisons the stream: reply, then close
        }
        tokio::select! {
            n = rd.read_buf(&mut inbuf) => {
                if n? == 0 { return Ok(()); }
            }
            Some(m) = push_rx.recv() => {
                let mut out = Vec::new();
                encode(&m, &mut out);
                while out.len() < MAX_PENDING && let Ok(m) = push_rx.try_recv() {
                    encode(&m, &mut out);
                }
                write_guarded(&mut wr, &out, kill).await?;
            }
            _ = kill.notified() => return Ok(()),
            _ = stop.changed() => return Ok(()),
        }
    }
}
