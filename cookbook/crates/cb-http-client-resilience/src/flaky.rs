//! The flaky server: HTTP/1.1 written by hand over TCP, so it can really drop a connection, cut a body short and
//! count the connections it accepts. A test scripts each name under `/s/<name>`: answer N follows `Beh` N of its
//! script. Other routes measure what the client does: `/gauge` counts requests in flight, `/big` and `/chunked` send
//! a large body, and `/file` serves ranges of a fixed file, breaking the first copy on request.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::sha256::{hex, sha256};
use crate::transcript::NAMES;

#[derive(Clone, Debug)]
pub(crate) enum Beh {
    Ok,
    Status(u16),
    Rate(u64), // 429 + Retry-After: secs
    Slow(u64), // answer 200 after N ms
    Drop,      // close the connection without a response
    Trunc,     // promise 100 bytes, send 10, close
}

#[derive(Default)]
pub(crate) struct Flaky {
    scripts: Mutex<HashMap<String, Vec<Beh>>>,
    counts: Mutex<HashMap<String, u32>>,
    pub(crate) log: Mutex<Vec<(String, String, Option<String>)>>, // (name, method, idempotency-key)
    pub(crate) accepts: AtomicU32,
    pub(crate) requests: AtomicU32,
    inflight: AtomicU32,
    pub(crate) max_inflight: AtomicU32,
    pub(crate) gate_open: AtomicBool, // `/gauge?hold=N` holds requests until N are in flight at once
    pub(crate) file_mode: AtomicU32, // 0 normal, 1 first full response is cut at 60_000 bytes, 2 wrong checksum header
    file_cut_done: AtomicBool,
    pub(crate) ranges: Mutex<Vec<String>>,
    pub(crate) big_bytes_sent: AtomicU64,
}

impl Flaky {
    pub(crate) fn script(&self, name: &str, s: Vec<Beh>) {
        self.scripts.lock().unwrap().insert(name.into(), s);
    }
    pub(crate) fn count(&self, name: &str) -> u32 {
        *self.counts.lock().unwrap().get(name).unwrap_or(&0)
    }
}
pub(crate) fn file_bytes() -> Vec<u8> {
    (0..200_000u32)
        .map(|i| (i.wrapping_mul(31).wrapping_add(7) >> 1) as u8)
        .collect()
}

async fn head(
    w: &mut (impl AsyncWriteExt + Unpin),
    status: u16,
    hs: &[(&str, String)],
    len: Option<usize>,
) {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        429 => "Too Many Requests",
        404 => "Not Found",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    };
    let mut s = format!("HTTP/1.1 {status} {reason}\r\n");
    for (k, v) in hs {
        s.push_str(&format!("{k}: {v}\r\n"));
    }
    match len {
        Some(n) => s.push_str(&format!("content-length: {n}\r\n")),
        None => s.push_str("transfer-encoding: chunked\r\n"),
    }
    s.push_str("\r\n");
    let _ = w.write_all(s.as_bytes()).await;
}
async fn full(
    w: &mut (impl AsyncWriteExt + Unpin),
    status: u16,
    hs: &[(&str, String)],
    body: &[u8],
) {
    head(w, status, hs, Some(body.len())).await;
    let _ = w.write_all(body).await;
}

async fn serve_conn(sock: TcpStream, st: Arc<Flaky>) {
    st.accepts.fetch_add(1, SeqCst);
    let (rd, mut w) = sock.into_split();
    let mut rd = BufReader::new(rd);
    loop {
        let mut line = String::new();
        if rd.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let mut it = line.split_whitespace();
        let (method, path) = (
            it.next().unwrap_or("").to_string(),
            it.next().unwrap_or("").to_string(),
        );
        let (mut clen, mut range, mut idem) = (0usize, None, None);
        loop {
            let mut h = String::new();
            if rd.read_line(&mut h).await.unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end().to_string();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => clen = v.trim().parse().unwrap_or(0),
                    "range" => range = Some(v.trim().to_string()),
                    "idempotency-key" => idem = Some(v.trim().to_string()),
                    _ => {}
                }
            }
        }
        let mut body = vec![0u8; clen];
        if rd.read_exact(&mut body).await.is_err() {
            return;
        }
        st.requests.fetch_add(1, SeqCst);
        if let Some(name) = path.strip_prefix("/s/") {
            let idx = {
                let mut c = st.counts.lock().unwrap();
                let e = c.entry(name.to_string()).or_insert(0);
                *e += 1;
                *e - 1
            };
            st.log
                .lock()
                .unwrap()
                .push((name.to_string(), method.clone(), idem));
            let beh = st
                .scripts
                .lock()
                .unwrap()
                .get(name)
                .and_then(|s| s.get(idx as usize).cloned())
                .unwrap_or(Beh::Ok);
            let ok = json!({"ok": true, "request_no": idx + 1}).to_string();
            match beh {
                Beh::Ok => {
                    full(
                        &mut w,
                        200,
                        &[("content-type", "application/json".into())],
                        ok.as_bytes(),
                    )
                    .await
                }
                Beh::Status(s) => {
                    full(&mut w, s, &[], format!("{{\"error\":{s}}}").as_bytes()).await
                }
                Beh::Rate(secs) => {
                    full(
                        &mut w,
                        429,
                        &[("retry-after", secs.to_string())],
                        b"{\"error\":\"slow down\"}",
                    )
                    .await
                }
                Beh::Slow(ms) => {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    full(&mut w, 200, &[], ok.as_bytes()).await
                }
                Beh::Drop => return,
                Beh::Trunc => {
                    head(&mut w, 200, &[], Some(100)).await;
                    let _ = w.write_all(b"0123456789").await;
                    return;
                }
            }
        } else if path == "/gauge" || path.starts_with("/gauge?") {
            let n = st.inflight.fetch_add(1, SeqCst) + 1;
            st.max_inflight.fetch_max(n, SeqCst);
            // `?hold=N`: wait until N requests are in flight at once, then open the gate for everyone. The reading
            // then shows what the client allows, not how the tasks happened to be scheduled.
            if let Some(want) = path
                .strip_prefix("/gauge?hold=")
                .and_then(|v| v.parse::<u32>().ok())
            {
                let give_up = tokio::time::Instant::now() + Duration::from_secs(10);
                while !st.gate_open.load(SeqCst) && tokio::time::Instant::now() < give_up {
                    if st.inflight.load(SeqCst) >= want {
                        st.gate_open.store(true, SeqCst);
                    } else {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
            st.inflight.fetch_sub(1, SeqCst);
            full(&mut w, 200, &[], b"ok").await;
        } else if path == "/big" {
            let blob = vec![b'x'; 1_000_000];
            head(&mut w, 200, &[], Some(blob.len())).await;
            let _ = w.write_all(&blob).await;
        } else if path == "/chunked" {
            head(&mut w, 200, &[], None).await;
            for _ in 0..60 {
                let chunk = vec![b'y'; 10_000];
                if w.write_all(format!("{:x}\r\n", chunk.len()).as_bytes())
                    .await
                    .is_err()
                    || w.write_all(&chunk).await.is_err()
                    || w.write_all(b"\r\n").await.is_err()
                {
                    return;
                }
                st.big_bytes_sent.fetch_add(10_000, SeqCst);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            let _ = w.write_all(b"0\r\n\r\n").await;
        } else if path == "/file" {
            let data = file_bytes();
            let sum = hex(&sha256(&data));
            let etag = format!("\"{}\"", &sum[..16]);
            let mut hs = vec![
                ("etag", etag),
                ("accept-ranges", "bytes".to_string()),
                (
                    "x-checksum-sha256",
                    if st.file_mode.load(SeqCst) == 2 {
                        "0".repeat(64)
                    } else {
                        sum
                    },
                ),
            ];
            if let Some(r) = range {
                st.ranges.lock().unwrap().push(r.clone());
                let start: usize = r
                    .trim_start_matches("bytes=")
                    .trim_end_matches('-')
                    .parse()
                    .unwrap_or(0);
                hs.push((
                    "content-range",
                    format!("bytes {start}-{}/{}", data.len() - 1, data.len()),
                ));
                full(&mut w, 206, &hs, &data[start..]).await;
            } else if st.file_mode.load(SeqCst) == 1 && !st.file_cut_done.swap(true, SeqCst) {
                head(&mut w, 200, &hs, Some(data.len())).await;
                let _ = w.write_all(&data[..60_000]).await;
                return; // connection dies mid-body
            } else {
                full(&mut w, 200, &hs, &data).await;
            }
        } else {
            full(&mut w, 404, &[], b"{}").await;
        }
    }
}

pub(crate) async fn start_flaky() -> (String, Arc<Flaky>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let st = Arc::new(Flaky::default());
    let s2 = st.clone();
    tokio::spawn(async move {
        loop {
            if let Ok((sock, _)) = l.accept().await {
                tokio::spawn(serve_conn(sock, s2.clone()));
            }
        }
    });
    NAMES
        .lock()
        .unwrap()
        .push((addr.to_string(), "flaky.test".into()));
    (format!("http://{addr}"), st)
}
