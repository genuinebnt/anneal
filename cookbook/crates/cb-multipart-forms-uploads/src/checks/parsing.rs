//! Section 2: a multipart body with two text fields and a file, shown byte by byte, parsed by the server and stored
//! under a name the server chose. Section 3, without a network: the parser gives the same events for every chunk size,
//! its buffer stays bounded, and the boundary and part headers parse at their edges.

use super::world::World;
use crate::client::{PartSpec, multipart_body, post_mp, show_raw};
use crate::multipart::{Ev, Mp, PartInfo, boundary_of, parse_part_headers};

pub async fn multipart_upload(w: &World) {
    let World { c, dir, .. } = w;
    let url = |p: &str| w.url(p);
    println!("\n==== 2. multipart/form-data: the bytes, the headers, the parse ====");
    let bnd = "----cookbookBoundary7MA4YWxk";
    let parts = [
        PartSpec {
            name: "title",
            filename: None,
            ctype: None,
            data: "Holiday \"2024\"".as_bytes(),
        },
        PartSpec {
            name: "note",
            filename: None,
            ctype: None,
            data: b"line1\r\nline2",
        },
        PartSpec {
            name: "doc",
            filename: Some("my notes (1).txt"),
            ctype: Some("text/plain"),
            data: b"hello from a file\n",
        },
    ];
    show_raw("request body", &multipart_body(bnd, &parts));
    let r = post_mp(
        c,
        url("/upload"),
        bnd,
        &parts,
        "upload: 2 text fields + 1 file",
    )
    .await;
    let j = r.json();
    assert_eq!(r.status, 200);
    assert_eq!(
        (j["fields"]["title"].as_str(), j["fields"]["note"].as_str()),
        (Some("Holiday \"2024\""), Some("line1\r\nline2"))
    );
    assert_eq!(
        (
            j["files"][0]["filename"].as_str(),
            j["files"][0]["bytes"].as_u64(),
            j["files"][0]["sniffed_type"].as_str()
        ),
        (Some("my_notes__1_.txt"), Some(18), Some("text/plain"))
    );
    let stored = j["files"][0]["stored_as"].as_str().unwrap().to_string();
    assert_eq!(
        std::fs::read(dir.join(&stored)).unwrap(),
        b"hello from a file\n"
    );
    println!(
        "   file stored as `{stored}` (server-chosen), client name kept only as sanitized metadata"
    );
}

pub fn chunking_invariant() {
    println!("\n==== 3. the parser is chunking-invariant (delimiter split across chunks) ====");
    let tricky: Vec<u8> =
        b"binary \r\n--Xy not-a-delimiter \r\n--Xyz also not \x00\xff--XyZ end".to_vec();
    let body = multipart_body(
        "XyZ",
        &[
            PartSpec {
                name: "a",
                filename: Some("a.bin"),
                ctype: Some("application/octet-stream"),
                data: &tricky,
            },
            PartSpec {
                name: "b",
                filename: None,
                ctype: None,
                data: b"",
            },
        ],
    );
    let collect = |size: usize| {
        let mut mp = Mp::new("XyZ");
        let (mut evs, mut data) = (vec![], vec![]);
        for ch in body.chunks(size) {
            for e in mp.feed(ch).unwrap() {
                match e {
                    Ev::Data(d) => data.extend(d),
                    other => evs.push(other),
                }
            }
        }
        mp.finish().unwrap();
        (evs, data, mp.max_buf)
    };
    let (ev_all, data_all, _) = collect(body.len());
    assert_eq!(data_all, tricky, "data containing near-delimiters survives");
    for size in [1, 2, 3, 5, 7, 13, 64] {
        let (e, d, max_buf) = collect(size);
        assert_eq!((&e, &d), (&ev_all, &data_all), "chunk size {size}");
        assert!(
            max_buf <= size + 160,
            "buffer bounded by chunk + delimiter/part headers (got {max_buf} for chunk {size})"
        );
    }
    println!(
        "   identical events for chunk sizes 1,2,3,5,7,13,64 and whole-body; buffer <= chunk + (delimiter or one part-header block)"
    );
    assert_eq!(
        ev_all[0],
        Ev::Start(PartInfo {
            name: "a".into(),
            filename: Some("a.bin".into()),
            ctype: Some("application/octet-stream".into()),
            extra: vec![]
        })
    );
    // boundary and header edge cases
    assert_eq!(
        boundary_of("multipart/form-data; boundary=\"a b;c\"").unwrap(),
        "a b;c"
    );
    assert_eq!(
        boundary_of("Multipart/Form-Data; charset=utf-8; BOUNDARY=xyz").unwrap(),
        "xyz"
    );
    assert!(
        boundary_of("multipart/form-data").is_err()
            && boundary_of("text/plain; boundary=x").is_err()
    );
    assert!(boundary_of(&format!("multipart/form-data; boundary={}", "x".repeat(71))).is_err());
    let h = parse_part_headers("content-disposition: form-data; name=\"we\\\"ird\"; filename=\"a;b.txt\"\r\nCONTENT-TYPE: Text/Plain\r\nContent-Transfer-Encoding: binary").unwrap();
    assert_eq!(
        (
            h.name.as_str(),
            h.filename.as_deref(),
            h.ctype.as_deref(),
            h.extra.len()
        ),
        ("we\"ird", Some("a;b.txt"), Some("text/plain"), 1)
    );
    let mut mp = Mp::new("b");
    assert!(
        mp.feed(b"--bXXX").is_err(),
        "garbage after the boundary line"
    );
    let mut mp = Mp::new("b");
    mp.feed(b"preamble text is ignored\r\n--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nval\r\n--b--\r\nepilogue ignored").unwrap();
    mp.finish().unwrap();
}
