//! The tokio comparison server. It reuses the same parser, router and response writer, so the load test compares
//! only the threading model.

use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::parser::{Limits, Parsed, parse_request, wants_keep_alive};
use crate::response::{can_keep_alive, error_response, write_response};
use crate::router::App;

pub(crate) struct TokioServer {
    pub(crate) addr: SocketAddr,
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) app: Arc<App>,
}

pub(crate) fn start_tokio(app: App, limits: Limits) -> TokioServer {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("runtime");
    let std_l = TcpListener::bind("127.0.0.1:0").expect("bind");
    std_l.set_nonblocking(true).unwrap();
    let addr = std_l.local_addr().unwrap();
    let app = Arc::new(app);
    let a2 = app.clone();
    rt.spawn(async move {
        let l = tokio::net::TcpListener::from_std(std_l).expect("listener");
        while let Ok((s, _)) = l.accept().await {
            a2.metrics.accepted.fetch_add(1, SeqCst);
            tokio::spawn(tokio_conn(s, a2.clone(), limits.clone()));
        }
    });
    TokioServer { addr, rt, app }
}

async fn tokio_conn(mut s: tokio::net::TcpStream, app: Arc<App>, lim: Limits) {
    let _ = s.set_nodelay(true);
    let (mut buf, mut tmp) = (Vec::<u8>::new(), [0u8; 8192]);
    loop {
        loop {
            match parse_request(&buf, &lim) {
                Parsed::Done(req, used) => {
                    buf.drain(..used);
                    let resp = app.handle(&req);
                    let keep = wants_keep_alive(&req) && can_keep_alive(req.minor, &resp);
                    let mut out = Vec::new();
                    let _ = write_response(&mut out, resp, req.method == "HEAD", keep, req.minor);
                    if s.write_all(&out).await.is_err() || !keep {
                        return;
                    }
                }
                Parsed::Bad(e) => {
                    let mut out = Vec::new();
                    let _ = write_response(&mut out, error_response(&e), false, false, 1);
                    let _ = s.write_all(&out).await;
                    return;
                }
                Parsed::Incomplete { .. } => break,
            }
        }
        match tokio::time::timeout(Duration::from_secs(5), s.read(&mut tmp)).await {
            Ok(Ok(n)) if n > 0 => buf.extend_from_slice(&tmp[..n]),
            _ => return,
        }
    }
}
