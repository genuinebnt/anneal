//! One connection from start to end: read, parse, route, write, and loop for keep-alive. Idle and request timeouts,
//! max requests per connection, `Expect: 100-continue`, and the lingering close after an error.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::AtomicI64;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use crate::parser::{Parsed, parse_request, wants_keep_alive};
use crate::response::{Response, can_keep_alive, error_response, write_response};
use crate::server::Shared;

/// Longest a worker spends on a lingering close, however steadily the peer keeps sending.
const LINGER_TOTAL: Duration = Duration::from_millis(500);

/// Close politely: send FIN, then read and discard what the peer still sends until it closes, goes quiet for
/// 50 ms, has sent 64 KiB or `LINGER_TOTAL` has passed.
fn lingering_close(mut s: TcpStream) {
    let _ = s.shutdown(Shutdown::Write);
    let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
    let began = Instant::now();
    let mut sink = [0u8; 4096];
    let mut total = 0;
    while began.elapsed() < LINGER_TOTAL {
        let Ok(n) = s.read(&mut sink) else { break };
        total += n;
        if n == 0 || total > 64 * 1024 {
            break;
        }
    }
}

pub(crate) fn serve_connection(sh: &Shared, mut stream: TcpStream) {
    let m = &sh.app.metrics;
    m.active.fetch_add(1, SeqCst);
    struct Active<'a>(&'a AtomicI64);
    impl Drop for Active<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, SeqCst);
        }
    }
    let _active = Active(&m.active);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let (mut buf, mut tmp) = (Vec::<u8>::with_capacity(4096), [0u8; 8192]);
    let (mut served, mut sent_continue) = (0usize, false);
    let mut last_activity = Instant::now();
    let mut partial_since: Option<Instant> = None;
    loop {
        if !buf.is_empty() {
            match parse_request(&buf, &sh.cfg.limits) {
                Parsed::Done(req, used) => {
                    buf.drain(..used); // whatever is left is the next pipelined request
                    (sent_continue, partial_since) = (false, None);
                    served += 1;
                    if served > 1 {
                        m.reused.fetch_add(1, SeqCst);
                    }
                    let resp = sh.app.handle(&req);
                    let keep = wants_keep_alive(&req)
                        && can_keep_alive(req.minor, &resp)
                        && served < sh.cfg.max_requests_per_conn
                        && !sh.stopping.load(SeqCst);
                    m.count_response(resp.status); // counted before the write: a client that has the response sees it counted
                    let head = req.method == "HEAD";
                    match write_response(&mut stream, resp, head, keep, req.minor) {
                        Ok(n) => m.bytes_out.fetch_add(n, SeqCst),
                        Err(_) => return,
                    };
                    if !keep {
                        lingering_close(stream);
                        return;
                    }
                    last_activity = Instant::now();
                    continue;
                }
                Parsed::Bad(e) => {
                    let resp = error_response(&e);
                    m.count_response(resp.status);
                    let _ = write_response(&mut stream, resp, false, false, 1);
                    lingering_close(stream);
                    return;
                }
                Parsed::Incomplete { expect_continue } => {
                    // Checked on every turn, not only after a silent read: a client that sends one byte
                    // just often enough would otherwise hold the worker (and shutdown) for ever.
                    let since = *partial_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= sh.cfg.request_timeout {
                        let resp = Response::text(408, "408 Request Timeout\n");
                        m.count_response(408);
                        let _ = write_response(&mut stream, resp, false, false, 1);
                        lingering_close(stream);
                        return;
                    }
                    if expect_continue && !sent_continue {
                        sent_continue = true;
                        if stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
                            return;
                        }
                    }
                }
            }
        }
        match stream.read(&mut tmp) {
            Ok(0) => return, // peer closed
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                last_activity = Instant::now();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                if buf.is_empty()
                    && (sh.stopping.load(SeqCst) || last_activity.elapsed() >= sh.cfg.idle_timeout)
                {
                    m.idle_closed.fetch_add(1, SeqCst);
                    return; // idle keep-alive connection: close it
                }
            }
            Err(_) => return,
        }
    }
}
