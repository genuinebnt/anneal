//! Streaming bodies. `download` resumes a broken transfer with `Range: bytes=N-` and `If-Range`, checks that the
//! server resumed at the right byte, and compares a SHA-256 of the whole file with the server's checksum header.
//! `get_limited` refuses a body by its `Content-Length`, or stops reading a chunked one once it passes the limit.

use futures_util::StreamExt;
use reqwest::Client;

use crate::sha256::{hex, sha256};
use crate::transcript::err_kind;

pub(crate) async fn download(c: &Client, url: &str) -> Result<(Vec<u8>, u32), String> {
    let (mut buf, mut reqs, mut etag, mut want_sum, mut total): (
        Vec<u8>,
        u32,
        Option<String>,
        Option<String>,
        usize,
    ) = (vec![], 0, None, None, 0);
    loop {
        reqs += 1;
        if reqs > 4 {
            return Err("too many resumes".into());
        }
        let mut rb = c.get(url);
        println!("\n# download request {reqs}");
        println!("> GET /file HTTP/1.1");
        if !buf.is_empty() {
            rb = rb
                .header("range", format!("bytes={}-", buf.len()))
                .header("if-range", etag.clone().unwrap());
            println!(
                "> range: bytes={}-\n> if-range: {}",
                buf.len(),
                etag.as_ref().unwrap()
            );
        }
        let r = rb.send().await.map_err(|e| e.to_string())?;
        println!("< HTTP/1.1 {}", r.status());
        for k in [
            "content-length",
            "content-range",
            "etag",
            "accept-ranges",
            "x-checksum-sha256",
        ] {
            if let Some(v) = r.headers().get(k) {
                println!("< {k}: {}", v.to_str().unwrap());
            }
        }
        match r.status().as_u16() {
            200 => {
                buf.clear();
                total = r.content_length().unwrap_or(0) as usize;
                etag = r
                    .headers()
                    .get("etag")
                    .map(|v| v.to_str().unwrap().to_string());
                want_sum = r
                    .headers()
                    .get("x-checksum-sha256")
                    .map(|v| v.to_str().unwrap().to_string());
            }
            206 => {
                let cr = r
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let start: usize = cr
                    .trim_start_matches("bytes ")
                    .split('-')
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(usize::MAX);
                if start != buf.len() {
                    return Err(format!("server resumed at {start}, we have {}", buf.len()));
                }
            }
            s => return Err(format!("HTTP {s}")),
        }
        let mut stream = r.bytes_stream();
        let mut failed = false;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(b) => buf.extend_from_slice(&b),
                Err(e) => {
                    println!(
                        "   ! stream broke after {} bytes: {}",
                        buf.len(),
                        err_kind(&e)
                    );
                    failed = true;
                    break;
                }
            }
        }
        if !failed && buf.len() == total.max(buf.len()) && (total == 0 || buf.len() >= total) {
            let got = hex(&sha256(&buf));
            return if Some(&got) == want_sum.as_ref() {
                println!("   checksum OK ({}...)", &got[..16]);
                Ok((buf, reqs))
            } else {
                Err(format!(
                    "checksum mismatch: got {}..., server said {}...",
                    &got[..8],
                    &want_sum.unwrap()[..8]
                ))
            };
        }
        if etag.is_none() {
            return Err("cannot resume without a validator".into());
        }
        println!("   ... resuming from byte {}", buf.len());
    }
}

// ---- response size limit
pub(crate) async fn get_limited(
    c: &Client,
    url: &str,
    limit: usize,
) -> (Result<usize, String>, usize) {
    let r = c.get(url).send().await.unwrap();
    if let Some(n) = r.content_length()
        && n as usize > limit
    {
        return (
            Err(format!("declared Content-Length {n} exceeds limit {limit}")),
            0,
        );
    }
    let (mut got, mut s) = (0usize, r.bytes_stream());
    while let Some(ch) = s.next().await {
        got += ch.unwrap().len();
        if got > limit {
            return (
                Err(format!(
                    "body exceeded limit {limit} (aborted after {got} bytes)"
                )),
                got,
            );
        }
    }
    (Ok(got), got)
}
