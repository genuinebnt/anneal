//! The client side: multipart bytes built by hand (quotes in names escaped, a Content-Type per part if given), a
//! printer that shows them with CR LF made visible, and one helper that posts them.

use reqwest::Client;

use crate::transcript::{Resp, call};
pub(crate) struct PartSpec<'a> {
    pub(crate) name: &'a str,
    pub(crate) filename: Option<&'a str>,
    pub(crate) ctype: Option<&'a str>,
    pub(crate) data: &'a [u8],
}
pub(crate) fn multipart_body(boundary: &str, parts: &[PartSpec]) -> Vec<u8> {
    let mut out = vec![];
    for p in parts {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
                p.name.replace('"', "\\\"")
            )
            .as_bytes(),
        );
        if let Some(f) = p.filename {
            out.extend_from_slice(format!("; filename=\"{}\"", f.replace('"', "\\\"")).as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        if let Some(c) = p.ctype {
            out.extend_from_slice(format!("Content-Type: {c}\r\n").as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(p.data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}
pub(crate) fn show_raw(title: &str, b: &[u8]) {
    println!("\n   raw bytes on the wire ({title}), CR LF made visible:");
    for (i, l) in String::from_utf8_lossy(b).split("\r\n").enumerate() {
        if i >= 14 {
            println!("   | ...");
            break;
        }
        let l = l.replace('\n', "\\n");
        println!(
            "   | {}\\r\\n",
            if l.chars().count() > 80 {
                format!("{}...", l.chars().take(80).collect::<String>())
            } else {
                l
            }
        );
    }
}
pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";
pub(crate) async fn post_mp(
    c: &Client,
    url: String,
    boundary: &str,
    parts: &[PartSpec<'_>],
    note: &str,
) -> Resp {
    call(
        c,
        c.post(url)
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(multipart_body(boundary, parts)),
        note,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multipart::{Ev, Mp};

    #[test]
    fn what_the_client_builds_the_parser_reads_back() {
        let parts = [PartSpec {
            name: "say \"hi\"",
            filename: Some("a\"b.txt"),
            ctype: Some("text/plain"),
            data: b"x\r\ny",
        }];
        let mut mp = Mp::new("Q");
        let ev = mp.feed(&multipart_body("Q", &parts)).unwrap();
        mp.finish().unwrap();
        match &ev[0] {
            Ev::Start(p) => {
                assert_eq!(p.name, "say \"hi\"");
                assert_eq!(p.filename.as_deref(), Some("a\"b.txt"));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(ev[1], Ev::Data(b"x\r\ny".to_vec()));
    }
}
