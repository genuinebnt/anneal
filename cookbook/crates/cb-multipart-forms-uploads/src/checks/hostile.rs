//! Sections 6 to 8: filenames that try to leave the folder, content that lies about its type (and the naive server
//! that believes it), and multipart bodies that are malformed, cut off or never end their headers.

use super::world::World;
use crate::client::{PNG, PartSpec, post_mp};
use crate::safety::clean_filename;
use crate::transcript::call;

pub async fn hostile_filenames(w: &World) {
    let c = &w.c;
    let url = |p: &str| w.url(p);
    let files_in_dir = || w.files_in_dir();
    println!("\n==== 6. hostile filenames ====");
    let before = files_in_dir();
    for evil in [
        "../../etc/passwd",
        "..\\..\\windows\\system32\\cmd.exe",
        "/etc/passwd",
        "a/b.txt",
        "nul\0byte.txt",
        "..",
        "...hidden/../x",
    ] {
        let r = post_mp(
            c,
            url("/upload"),
            "E",
            &[PartSpec {
                name: "f",
                filename: Some(evil),
                ctype: Some("text/plain"),
                data: b"pwn",
            }],
            &format!("filename {:?}", evil),
        )
        .await;
        assert_eq!(r.status, 400, "{evil:?} must be rejected");
    }
    assert_eq!(
        files_in_dir(),
        before,
        "nothing was written anywhere, nothing escaped {}",
        "the upload directory"
    );
    assert_eq!(
        clean_filename("résumé final.pdf").unwrap(),
        "r_sum__final.pdf"
    );
    assert_eq!(clean_filename(".bashrc").unwrap(), "bashrc");
    assert!(clean_filename("").is_err());
}

pub async fn sniffing(w: &World) {
    let c = &w.c;
    let url = |p: &str| w.url(p);
    println!("\n==== 7. sniffing vs trusting the client's Content-Type ====");
    let html = b"<html><script>alert(document.cookie)</script></html>";
    let r = post_mp(
        c,
        url("/upload"),
        "S",
        &[PartSpec {
            name: "avatar",
            filename: Some("me.png"),
            ctype: Some("image/png"),
            data: html,
        }],
        "HTML disguised as image/png",
    )
    .await;
    assert_eq!(r.status, 415);
    assert!(r.json()["error"].as_str().unwrap().contains("text/html"));
    let r = post_mp(
        c,
        url("/upload"),
        "S",
        &[PartSpec {
            name: "avatar",
            filename: Some("me.png"),
            ctype: Some("image/png"),
            data: PNG,
        }],
        "a real PNG header",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["files"][0]["sniffed_type"].as_str()),
        (200, Some("image/png"))
    );
    let r = post_mp(
        c,
        url("/upload"),
        "S",
        &[PartSpec {
            name: "doc",
            filename: Some("run.exe"),
            ctype: Some("text/plain"),
            data: b"MZ\x90\x00\x03\x00",
        }],
        "binary claiming to be text/plain",
    )
    .await;
    assert_eq!(r.status, 415);
    let r = post_mp(
        c,
        url("/upload?trust=client"),
        "S",
        &[PartSpec {
            name: "avatar",
            filename: Some("me.png"),
            ctype: Some("image/png"),
            data: html,
        }],
        "the NAIVE server (trusts the declared type) accepts the very same payload",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["files"][0]["sniffed_type"].as_str()),
        (200, Some("text/html"))
    );
    println!(
        "   => serve user uploads from another origin with `Content-Disposition: attachment` and `X-Content-Type-Options: nosniff`."
    );
}

pub async fn malformed_multipart(w: &World) {
    let c = &w.c;
    let url = |p: &str| w.url(p);
    println!("\n==== 8. malformed multipart ====");
    let r = call(
        c,
        c.post(url("/upload"))
            .header("content-type", "multipart/form-data")
            .body("x"),
        "no boundary parameter",
    )
    .await;
    assert_eq!(r.status, 400);
    let r = call(
        c,
        c.post(url("/upload"))
            .header("content-type", "application/json")
            .body("{}"),
        "wrong content type",
    )
    .await;
    assert_eq!(r.status, 400);
    let r = call(c, c.post(url("/upload")).header("content-type", "multipart/form-data; boundary=Q").body("--Q\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nvalue but the body just stops"), "truncated body: no closing boundary").await;
    assert_eq!(r.status, 400);
    let r = call(
        c,
        c.post(url("/upload"))
            .header("content-type", "multipart/form-data; boundary=Q")
            .body(format!("--Q\r\nX-Pad: {}", "a".repeat(9000))),
        "part headers that never end",
    )
    .await;
    assert_eq!(r.status, 400);
    assert!(r.json()["error"].as_str().unwrap().contains("too large"));
}
