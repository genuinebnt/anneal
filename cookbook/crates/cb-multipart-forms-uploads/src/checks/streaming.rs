//! Section 4: a 6 MB upload streamed in 64 KiB chunks, stored intact, while the parser buffers about one chunk.
//! Section 5: a file over the limit gets 413, and the part already written is deleted.

use axum::body::Bytes;

use super::world::World;
use crate::client::{PNG, PartSpec, post_mp};
use crate::safety::{FNV0, fnv};
use crate::transcript::call;

pub async fn streaming_upload(w: &World) {
    let World { c, dir, .. } = w;
    let url = |p: &str| w.url(p);
    println!("\n==== 4. streaming a 6 MB upload to disk with bounded memory ====");
    const N_CHUNKS: usize = 94;
    let gen_chunk = |i: usize| -> Bytes {
        Bytes::from(
            (0..65_536usize)
                .map(|j| ((i * 7 + j * 13) % 251) as u8)
                .collect::<Vec<u8>>(),
        )
    };
    let (mut want, mut want_len) = (FNV0, 0usize);
    for i in 0..N_CHUNKS {
        let ch = gen_chunk(i);
        want = fnv(want, &ch);
        want_len += ch.len();
    }
    let head = Bytes::from("--B\r\nContent-Disposition: form-data; name=\"movie\"; filename=\"big.png\"\r\nContent-Type: image/png\r\n\r\n".to_string());
    let tail = Bytes::from_static(b"\r\n--B--\r\n");
    // the file is PNG-prefixed so the sniffing policy accepts it as image/png; the rest is binary
    let first = Bytes::from([PNG, &gen_chunk(0)[PNG.len()..]].concat());
    let mut hasher_first = fnv(FNV0, &first);
    let chunks: Vec<Bytes> = std::iter::once(head)
        .chain(std::iter::once(first))
        .chain((1..N_CHUNKS).map(&gen_chunk))
        .chain(std::iter::once(tail))
        .collect();
    for i in 1..N_CHUNKS {
        hasher_first = fnv(hasher_first, &gen_chunk(i));
    }
    let stream = futures_util::stream::iter(chunks.into_iter().map(Ok::<_, std::io::Error>));
    let r = call(
        c,
        c.post(url("/upload-big"))
            .header("content-type", "multipart/form-data; boundary=B")
            .body(reqwest::Body::wrap_stream(stream)),
        "6 MB body sent as a stream (chunked transfer-encoding)",
    )
    .await;
    let j = r.json();
    assert_eq!(r.status, 200, "{}", r.body);
    let f = &j["files"][0];
    assert_eq!(f["bytes"].as_u64(), Some(want_len as u64));
    assert_eq!(
        f["fnv"].as_str(),
        Some(format!("{hasher_first:016x}").as_str()),
        "bytes on disk match what was sent"
    );
    let on_disk = std::fs::metadata(dir.join(f["stored_as"].as_str().unwrap()))
        .unwrap()
        .len();
    assert_eq!(on_disk as usize, want_len);
    let (mb, mc) = (
        j["max_buffered"].as_u64().unwrap(),
        j["max_network_chunk"].as_u64().unwrap(),
    );
    println!(
        "   upload {} bytes; largest network chunk {mc}; parser buffered at most {mb} bytes ({:.2}% of the upload)",
        want_len,
        100.0 * mb as f64 / want_len as f64
    );
    assert!(
        mb <= mc + 128 && mb < 1_000_000,
        "memory is bounded by one chunk, not by the file size"
    );
}

pub async fn size_limit(w: &World) {
    let c = &w.c;
    let url = |p: &str| w.url(p);
    let files_in_dir = || w.files_in_dir();
    println!("\n==== 5. size limit => 413, partial file removed ====");
    let before = files_in_dir();
    let huge = vec![b'a'; 1_500_000];
    let r = post_mp(
        c,
        url("/upload"),
        "L",
        &[PartSpec {
            name: "f",
            filename: Some("big.txt"),
            ctype: Some("text/plain"),
            data: &huge,
        }],
        "1.5 MB file against a 1 MB limit",
    )
    .await;
    assert_eq!(r.status, 413);
    assert_eq!(
        files_in_dir(),
        before,
        "the partially written temp file was deleted"
    );
}
