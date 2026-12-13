//! Section 3: the client cache on an injected clock. Every step asserts where the answer came from (fresh copy,
//! revalidated, network) and the exact number of hits the server has seen.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::world::World;
use crate::cache::{HttpCache, Src};
use crate::transcript::{plain_client, title};

pub async fn client_cache(w: &World) {
    let World { state, srv, .. } = w;
    title("3. client-side cache: freshness + revalidation with an injectable clock");
    let now = Arc::new(AtomicU64::new(1_000));
    let mut cache = HttpCache::new(plain_client(), now.clone());
    let step = |label: &str, src: Src, expect: Src, hits: u32, actual_hits: u32| {
        println!("{label:<52} -> {src:?} (server hits so far: {actual_hits})");
        assert_eq!(src, expect, "{label}");
        assert_eq!(actual_hits, hits, "{label}: network hits");
    };
    let u = srv.url("/cc/max-age");
    let (b, s) = cache.get(&u).await;
    assert_eq!(b, "resource max-age v1");
    step(
        "max-age=60 first GET (cold)",
        s,
        Src::Network,
        1,
        state.hits("max-age"),
    );
    let (_, s) = cache.get(&u).await;
    step(
        "again immediately (fresh, no network)",
        s,
        Src::Fresh,
        1,
        state.hits("max-age"),
    );
    now.fetch_add(59, Ordering::SeqCst);
    let (_, s) = cache.get(&u).await;
    step("+59s still fresh", s, Src::Fresh, 1, state.hits("max-age"));
    now.fetch_add(2, Ordering::SeqCst);
    let (b, s) = cache.get(&u).await;
    assert_eq!(b, "resource max-age v1", "304 served the cached body");
    step(
        "+61s stale: conditional GET -> 304",
        s,
        Src::Revalidated,
        2,
        state.hits("max-age"),
    );
    let (_, s) = cache.get(&u).await;
    step(
        "fresh again after revalidation",
        s,
        Src::Fresh,
        2,
        state.hits("max-age"),
    );

    let u = srv.url("/cc/no-cache");
    let (_, s1) = cache.get(&u).await;
    let (_, s2) = cache.get(&u).await;
    let (_, s3) = cache.get(&u).await;
    assert_eq!(
        (s1, s2, s3),
        (Src::Network, Src::Revalidated, Src::Revalidated)
    );
    step(
        "no-cache x3: 1 full + 2 conditional",
        s3,
        Src::Revalidated,
        3,
        state.hits("no-cache"),
    );

    let u = srv.url("/cc/no-store");
    let (_, s1) = cache.get(&u).await;
    let (_, s2) = cache.get(&u).await;
    assert_eq!((s1, s2), (Src::Network, Src::Network));
    step(
        "no-store x2: both full downloads, nothing stored",
        s2,
        Src::Network,
        2,
        state.hits("no-store"),
    );
    assert!(!cache.is_stored(&u));

    let u = srv.url("/cc/immutable");
    cache.get(&u).await;
    now.fetch_add(86_400 * 30, Ordering::SeqCst);
    let (_, s) = cache.get(&u).await;
    step(
        "immutable, 30 days later: still fresh",
        s,
        Src::Fresh,
        1,
        state.hits("immutable"),
    );
    // a 304 without Cache-Control keeps "no-cache"; one that sends a new header replaces the old
    for (path, third) in [
        ("/reval/silent", Src::Revalidated),
        ("/reval/changed", Src::Fresh),
    ] {
        let u = srv.url(path);
        let mut seen = vec![];
        for _ in 0..3 {
            seen.push(cache.get(&u).await.1);
        }
        assert_eq!(seen, [Src::Network, Src::Revalidated, third], "{path}");
    }

    let u = srv.url("/cc/unknown");
    cache.get(&u).await;
    assert!(!cache.is_stored(&u), "a 404 is not stored");
    println!();
}
