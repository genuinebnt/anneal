//! The server. `/form` uses the hand-written urlencoded parser (with a 4 KiB body limit), `/form-axum` uses axum's
//! `Form` for comparison, and `/upload` and `/upload-big` stream multipart bodies to disk: one megabyte and eight
//! megabytes per file. A failed upload deletes every file it started. `?trust=client` is the naive server that
//! believes the declared type.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::SeqCst;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::post;
use axum::{Form, Router};
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;

use crate::multipart::{Ev, Mp, PartInfo, boundary_of};
use crate::safety::{ALLOWED, FNV0, clean_filename, fnv, sniff};
use crate::urlencoded::{group, parse_urlencoded};
fn reply(status: u16, v: Value) -> Response {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from(v.to_string()))
        .unwrap()
}
fn fail(status: u16, msg: &str) -> Response {
    reply(status, json!({"error": msg}))
}

async fn form_own(body: Bytes) -> Response {
    match std::str::from_utf8(&body)
        .map_err(|e| e.to_string())
        .and_then(parse_urlencoded)
    {
        Ok(p) => reply(200, group(p)),
        Err(e) => fail(400, &e),
    }
}
async fn form_axum(Form(p): Form<Vec<(String, String)>>) -> Response {
    reply(200, group(p))
}

struct Up {
    dir: PathBuf,
    limit: usize,
    n: AtomicU32,
}
struct Cur {
    info: PartInfo,
    text: Vec<u8>,
    file: Option<(tokio::fs::File, PathBuf, usize, Vec<u8>, u64)>,
}

async fn upload(
    State(up): State<Arc<Up>>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let mut made = vec![];
    let res = upload_inner(
        &up,
        q.get("trust").map(String::as_str) == Some("client"),
        &headers,
        body,
        &mut made,
    )
    .await;
    match res {
        Ok(v) => reply(200, v),
        Err((s, m)) => {
            for p in made {
                let _ = tokio::fs::remove_file(p).await;
            }
            fail(s, &m)
        } // never leave partial files
    }
}
async fn upload_inner(
    up: &Up,
    trust_client: bool,
    headers: &HeaderMap,
    body: Body,
    made: &mut Vec<PathBuf>,
) -> Result<Value, (u16, String)> {
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let boundary = boundary_of(ct).map_err(|e| (if ct.is_empty() { 415 } else { 400 }, e))?;
    let (mut mp, mut stream) = (Mp::new(&boundary), body.into_data_stream());
    let (mut fields, mut files, mut cur) = (Map::new(), vec![], None::<Cur>);
    let (mut max_chunk, mut total, mut too_big) = (0usize, 0usize, false);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| (400, format!("body error: {e}")))?;
        max_chunk = max_chunk.max(chunk.len());
        total += chunk.len();
        if too_big {
            if total > up.limit * 8 {
                break;
            }
            continue;
        } // drain (discard) so the client can read our 413, but only up to a cap
        for ev in mp.feed(&chunk).map_err(|e| (400, e))? {
            match ev {
                Ev::Start(info) => {
                    let file = if let Some(raw) = &info.filename {
                        clean_filename(raw).map_err(|e| (400, e))?;
                        let path = up
                            .dir
                            .join(format!("upload-{}.bin", up.n.fetch_add(1, SeqCst) + 1)); // OUR name, never theirs
                        made.push(path.clone());
                        Some((
                            tokio::fs::File::create(&path)
                                .await
                                .map_err(|e| (500, e.to_string()))?,
                            path,
                            0usize,
                            vec![],
                            FNV0,
                        ))
                    } else {
                        None
                    };
                    cur = Some(Cur {
                        info,
                        text: vec![],
                        file,
                    });
                }
                Ev::Data(d) => {
                    let c = cur.as_mut().unwrap();
                    match &mut c.file {
                        Some((f, _, size, first, h)) => {
                            *size += d.len();
                            if *size > up.limit {
                                too_big = true;
                                break;
                            }
                            if first.len() < 16 {
                                first.extend_from_slice(&d[..d.len().min(16 - first.len())]);
                            }
                            *h = fnv(*h, &d);
                            f.write_all(&d).await.map_err(|e| (500, e.to_string()))?;
                        }
                        None => {
                            c.text.extend_from_slice(&d);
                            if c.text.len() > 64 * 1024 {
                                return Err((413, "text field too large".into()));
                            }
                        }
                    }
                }
                Ev::End => {
                    let c = cur.take().unwrap();
                    match c.file {
                        Some((mut f, path, size, first, h)) => {
                            f.flush().await.map_err(|e| (500, e.to_string()))?;
                            let claimed = c
                                .info
                                .ctype
                                .clone()
                                .unwrap_or("application/octet-stream".into());
                            let real = sniff(&first);
                            if !trust_client && (real != claimed || !ALLOWED.contains(&real)) {
                                return Err((
                                    415,
                                    format!(
                                        "file content looks like {real} but was declared as {claimed} (allowed: {ALLOWED:?})"
                                    ),
                                ));
                            }
                            files.push(json!({"field": c.info.name, "filename": clean_filename(c.info.filename.as_deref().unwrap()).unwrap(), "stored_as": path.file_name().unwrap().to_string_lossy(),
                                "bytes": size, "claimed_type": claimed, "sniffed_type": real, "fnv": format!("{h:016x}")}));
                        }
                        None => {
                            fields.insert(
                                c.info.name,
                                json!(
                                    String::from_utf8(c.text).map_err(|_| (
                                        400,
                                        "text field is not UTF-8".to_string()
                                    ))?
                                ),
                            );
                        }
                    }
                }
            }
        }
    }
    if too_big {
        return Err((413, format!("file exceeds the {} byte limit", up.limit)));
    }
    mp.finish().map_err(|e| (400, e))?;
    Ok(
        json!({"fields": fields, "files": files, "max_buffered": mp.max_buf, "max_network_chunk": max_chunk, "total_bytes": total}),
    )
}

/// The routes, with uploads stored in `dir`.
pub(crate) fn app(dir: &Path) -> Router {
    let small = Arc::new(Up {
        dir: dir.to_path_buf(),
        limit: 1_000_000,
        n: AtomicU32::new(0),
    });
    let big = Arc::new(Up {
        dir: dir.to_path_buf(),
        limit: 8_000_000,
        n: AtomicU32::new(100),
    });
    Router::new()
        .route("/form", post(form_own).layer(DefaultBodyLimit::max(4096)))
        .route("/form-axum", post(form_axum))
        .route("/upload", post(upload))
        .with_state(small.clone())
        .merge(
            Router::new()
                .route("/upload-big", post(upload))
                .with_state(big),
        )
}
