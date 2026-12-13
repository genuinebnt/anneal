//! What the server must not trust. A filename is attacker-controlled: anything path-like is refused and the rest is
//! reduced to a safe alphabet (the file is stored under a name the server picks anyway). A declared Content-Type is a
//! claim: the first bytes are sniffed and must agree, and be on the allowed list. FNV-1a fingerprints what was stored.
/// Filenames from clients are attacker-controlled. Reject anything path-like; whitelist what remains.
pub(crate) fn clean_filename(raw: &str) -> Result<String, String> {
    if raw.contains('/') || raw.contains('\\') || raw.contains('\0') || raw.contains("..") {
        return Err(format!("unsafe filename {raw:?}"));
    }
    let s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_start_matches('.').to_string(); // no hidden files
    if s.is_empty() {
        Err("empty filename".into())
    } else {
        Ok(s.chars().take(100).collect())
    }
}
/// Magic-number sniffing of the first bytes.
pub(crate) fn sniff(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if b.starts_with(b"GIF8") {
        "image/gif"
    } else if b.starts_with(b"%PDF-") {
        "application/pdf"
    } else if b.starts_with(b"PK\x03\x04") {
        "application/zip"
    } else if !b.is_empty()
        && b.iter()
            .all(|c| matches!(c, b'\t' | b'\n' | b'\r' | 0x20..=0x7e))
    {
        let l = String::from_utf8_lossy(b).to_ascii_lowercase();
        if l.starts_with('<') {
            "text/html"
        } else {
            "text/plain"
        }
    } else {
        "application/octet-stream"
    }
}
pub(crate) const ALLOWED: [&str; 4] = ["image/png", "image/jpeg", "application/pdf", "text/plain"];
pub(crate) fn fnv(mut h: u64, d: &[u8]) -> u64 {
    for b in d {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    h
}
pub(crate) const FNV0: u64 = 0xcbf29ce484222325;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_and_odd_characters_replaced() {
        assert_eq!(clean_filename(&"a".repeat(300)).unwrap().len(), 100);
        assert_eq!(clean_filename("my file?.txt").unwrap(), "my_file_.txt");
        assert!(clean_filename("...").is_err(), "nothing is left");
    }

    #[test]
    fn sniffing_reads_the_first_bytes() {
        assert_eq!(sniff(b"%PDF-1.7"), "application/pdf");
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(
            sniff(b"  <svg>"),
            "text/plain",
            "only a leading `<` counts as HTML here"
        );
        assert_eq!(sniff(b""), "application/octet-stream");
    }

    #[test]
    fn fnv_has_the_published_test_value() {
        assert_eq!(fnv(FNV0, b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(fnv(FNV0, b""), FNV0);
    }
}
