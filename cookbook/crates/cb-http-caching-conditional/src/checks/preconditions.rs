//! Section 7: a create-only PUT, a server that demands `If-Match`, a lost update refused with 412, `If-None-Match`
//! that cannot get round the rule, an unreadable `If-Match` that matches nothing, and a cap on stored notes.

use super::world::World;
use crate::server::MAX_NOTES;
use crate::transcript::{send, title};

pub async fn preconditions(w: &World) {
    let World { srv, c, .. } = w;
    title("7. If-Match / If-None-Match preconditions: 412 on lost update");
    let r = send(
        c,
        c.put(srv.url("/notes/a"))
            .header("if-none-match", "*")
            .body("v1"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 201, "create-only PUT");
    let e1 = r.h("etag").to_string();
    let r = send(
        c,
        c.put(srv.url("/notes/a"))
            .header("if-none-match", "*")
            .body("again"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 412, "already exists");
    let r = send(c, c.put(srv.url("/notes/a")).body("blind overwrite")).await;
    assert_eq!(r.status.as_u16(), 428, "server demands a precondition");
    let r = send(
        c,
        c.put(srv.url("/notes/a"))
            .header("if-match", &e1)
            .body("alice's edit"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 200);
    let e2 = r.h("etag").to_string();
    assert_ne!(e1, e2);
    // If-None-Match must not be a way round the If-Match rule
    for (tag, want) in [("\"something-else\"", 428), (e2.as_str(), 412)] {
        let rb = c.put(srv.url("/notes/a")).header("if-none-match", tag);
        let r = send(c, rb.body("sneaky overwrite")).await;
        assert_eq!(r.status.as_u16(), want, "If-None-Match: {tag}");
    }
    let r = send(
        c,
        c.put(srv.url("/notes/a"))
            .header("if-match", &e1)
            .body("bob's edit (based on stale v1)"),
    )
    .await;
    assert_eq!(
        r.status.as_u16(),
        412,
        "bob's write would have clobbered alice's"
    );
    let r = c.get(srv.url("/notes/a")).send().await.unwrap();
    assert_eq!(r.text().await.unwrap(), "alice's edit");
    let r = send(
        c,
        c.put(srv.url("/notes/a"))
            .header("if-match", &e2)
            .body("bob re-reads and retries"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 200);

    // an If-Match that is not text must not be ignored: there is nothing it can match
    let unreadable = reqwest::header::HeaderValue::from_bytes(b"\xff").unwrap();
    for url in [srv.url("/notes/never-made"), srv.url("/notes/a")] {
        let rb = c.put(&url).header("if-match", unreadable.clone());
        let status = rb.body("x").send().await.unwrap().status();
        assert_eq!(status.as_u16(), 412, "{url}");
    }

    // the number of stored notes is bounded ("a" is already one of them)
    for i in 1..=MAX_NOTES {
        let url = srv.url(&format!("/notes/extra-{i}"));
        let status = c.put(url).body("x").send().await.unwrap().status();
        let want = if i < MAX_NOTES { 201 } else { 507 };
        assert_eq!(status.as_u16(), want, "note number {}", i + 1);
    }
}
