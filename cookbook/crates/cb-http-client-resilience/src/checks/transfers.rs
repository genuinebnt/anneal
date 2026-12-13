//! Sections 9 to 11: a pooled client reuses one connection (the server counts accepts), a download broken mid-body
//! resumes and is checked, and a body over the limit is refused or cut off.

use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use reqwest::Client;

use super::World;
use crate::download::{download, get_limited};
use crate::flaky::file_bytes;
use crate::retry::Robust;

pub async fn transfers(w: &World) {
    let (base, st) = (&w.base, &w.st);
    let u = |p: &str| format!("{base}{p}");
    println!("\n==== 9. connection pooling (counting accepts on the server) ====");
    let (a0, r0) = (st.accepts.load(SeqCst), st.requests.load(SeqCst));
    let pooled = Robust::new(Duration::from_secs(2), true);
    for _ in 0..8 {
        assert!(
            pooled
                .c
                .get(u("/s/pool"))
                .send()
                .await
                .unwrap()
                .text()
                .await
                .is_ok()
        );
    }
    let (da, dr) = (st.accepts.load(SeqCst) - a0, st.requests.load(SeqCst) - r0);
    println!("   pooled client: {dr} requests over {da} TCP connection(s)");
    // hyper hands a connection back to the pool from another task, so a request now and then opens a second one
    assert_eq!(dr, 8);
    assert!(
        da < dr,
        "the pooled client reused its connections: {dr} requests over {da}"
    );
    let (a0, r0) = (st.accepts.load(SeqCst), st.requests.load(SeqCst));
    let unpooled = Robust::new(Duration::from_secs(2), false);
    for _ in 0..8 {
        unpooled
            .c
            .get(u("/s/pool"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
    }
    let (da, dr) = (st.accepts.load(SeqCst) - a0, st.requests.load(SeqCst) - r0);
    println!("   pool disabled: {dr} requests over {da} TCP connections (a handshake each time)");
    assert_eq!((dr, da), (8, 8));

    println!("\n==== 10. streaming download: resume with Range + checksum ====");
    st.file_mode.store(1, SeqCst);
    let c = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let (data, reqs) = download(&c, &u("/file")).await.unwrap();
    assert_eq!((data.len(), reqs), (200_000, 2));
    assert_eq!(data, file_bytes());
    assert_eq!(
        st.ranges.lock().unwrap().clone(),
        vec!["bytes=60000-".to_string()],
        "the second request resumed exactly where the first died"
    );
    st.file_mode.store(2, SeqCst);
    let e = download(&c, &u("/file")).await.unwrap_err();
    println!("   corrupted transfer detected: {e}");
    assert!(e.contains("checksum mismatch"));

    println!("\n==== 11. response size limit ====");
    let (r, got) = get_limited(&c, &u("/big"), 100_000).await;
    println!("   /big      -> {r:?} (body bytes read: {got})");
    assert!(r.unwrap_err().contains("Content-Length") && got == 0);
    let (r, got) = get_limited(&c, &u("/chunked"), 100_000).await;
    println!("   /chunked  -> {r:?}");
    assert!(r.is_err() && got > 100_000 && got < 100_000 + 100_000);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sent = st.big_bytes_sent.load(SeqCst);
    println!("   server managed to send only {sent} of 600000 bytes before our abort");
    assert!(sent < 600_000, "aborting the stream stops the transfer");
    let (r, _) = get_limited(&c, &u("/s/pool"), 100_000).await;
    assert!(r.is_ok());
}
