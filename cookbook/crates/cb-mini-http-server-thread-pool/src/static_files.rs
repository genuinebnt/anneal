//! Static files: `ETag` and `Last-Modified` with conditional GET (304), `Range` (206 and 416), and protection against
//! path traversal, encoded or through a symlink.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::parser::{Request, pct_decode};
use crate::response::Response;

pub(crate) fn http_date(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // civil-from-days (Howard Hinnant): days since 1970-01-01 -> y/m/d
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    const WD: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        WD[((days + 4).rem_euclid(7)) as usize],
        d,
        MN[(m - 1) as usize],
        y,
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub(crate) enum RangeSpec {
    Ignore,
    Bytes(usize, usize), // inclusive
    Unsatisfiable,
}

pub(crate) fn parse_range(h: &str, len: usize) -> RangeSpec {
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return RangeSpec::Ignore;
    };
    if spec.contains(',') {
        return RangeSpec::Ignore; // multipart/byteranges is optional; serving the full body is allowed
    }
    let Some((a, b)) = spec.split_once('-') else {
        return RangeSpec::Ignore;
    };
    // Digits only (`str::parse` would also take "+5"). A number too big for `usize` is just very large.
    let number = |t: &str| {
        (!t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()))
            .then(|| t.parse().unwrap_or(usize::MAX))
    };
    if a.is_empty() {
        // suffix range: the last n bytes
        return match number(b) {
            Some(0) => RangeSpec::Unsatisfiable,
            Some(n) if len > 0 => RangeSpec::Bytes(len.saturating_sub(n), len - 1),
            Some(_) => RangeSpec::Unsatisfiable,
            None => RangeSpec::Ignore,
        };
    }
    let Some(start) = number(a) else {
        return RangeSpec::Ignore;
    };
    let end = if b.is_empty() {
        usize::MAX
    } else {
        match number(b) {
            Some(e) if e >= start => e,
            _ => return RangeSpec::Ignore, // syntactically invalid: ignore the header
        }
    };
    if start >= len {
        return RangeSpec::Unsatisfiable;
    }
    RangeSpec::Bytes(start, end.min(len - 1))
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) {
        Some("txt") => "text/plain; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

pub(crate) fn serve_static(root: &Path, rest: &str, req: &Request) -> Response {
    let forbidden = || Response::text(403, "403 Forbidden\n");
    let Some(decoded) = pct_decode(rest) else {
        return Response::text(400, "bad percent-encoding\n");
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return forbidden();
    }
    let mut p = root.to_path_buf();
    for seg in decoded.split('/') {
        match seg {
            "" | "." => {}
            ".." => return forbidden(), // layer 1: refuse any parent segment, even if it would stay inside
            s => p.push(s),
        }
    }
    let Ok(canon) = fs::canonicalize(&p) else {
        return Response::text(404, "not found\n");
    };
    if !canon.starts_with(root) {
        return forbidden(); // layer 2: symlinks that escape the root resolve outside it
    }
    let Ok(meta) = fs::metadata(&canon) else {
        return Response::text(404, "not found\n");
    };
    if !meta.is_file() {
        return Response::text(404, "not found\n");
    }
    let Ok(data) = fs::read(&canon) else {
        return Response::text(404, "not found\n");
    };
    let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
    let etag = format!(
        "\"{:x}-{:x}\"",
        data.len(),
        mtime
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let last_modified = http_date(mtime);
    let base = |r: Response| {
        r.header("ETag", etag.clone())
            .header("Last-Modified", last_modified.clone())
            .header("Accept-Ranges", "bytes")
    };
    // Conditional GET: If-None-Match wins over If-Modified-Since (RFC 9110 section 13.2.2).
    let not_modified = match req.header("if-none-match") {
        Some(inm) => {
            inm.trim() == "*"
                || inm
                    .split(',')
                    .any(|t| t.trim().trim_start_matches("W/") == etag)
        }
        None => req.header("if-modified-since") == Some(last_modified.as_str()),
    };
    if not_modified {
        return base(Response::new(304));
    }
    let ct = content_type(&canon);
    // Range is defined for GET only (RFC 9110 section 14.2): HEAD describes the whole file.
    let range = req.header("range").filter(|_| req.method == "GET");
    match range.map(|h| parse_range(h, data.len())) {
        Some(RangeSpec::Bytes(s, e)) => base(Response::new(206))
            .header("Content-Type", ct)
            .header("Content-Range", format!("bytes {s}-{e}/{}", data.len()))
            .bytes(data[s..=e].to_vec()),
        Some(RangeSpec::Unsatisfiable) => base(Response::new(416))
            .header("Content-Range", format!("bytes */{}", data.len()))
            .header("Content-Type", "text/plain")
            .bytes(b"416 range not satisfiable\n".to_vec()),
        _ => base(Response::new(200))
            .header("Content-Type", ct)
            .bytes(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffix_open_and_clamped_ranges() {
        assert!(matches!(
            parse_range("bytes=-3", 10),
            RangeSpec::Bytes(7, 9)
        ));
        assert!(matches!(
            parse_range("bytes=4-", 10),
            RangeSpec::Bytes(4, 9)
        ));
        assert!(matches!(
            parse_range("bytes=8-20", 10),
            RangeSpec::Bytes(8, 9)
        ));
        assert!(matches!(
            parse_range("bytes=10-", 10),
            RangeSpec::Unsatisfiable
        ));
        assert!(
            matches!(parse_range("bytes=0-1,4-5", 10), RangeSpec::Ignore),
            "several ranges: send it all"
        );
    }

    #[test]
    fn traversal_is_refused_before_the_disk_is_touched() {
        let req = Request::default();
        let root = Path::new("/this/root/does/not/exist");
        for evil in ["../x", "%2e%2e/x", "a/%2e%2e%2f%2e%2e/x"] {
            assert_eq!(serve_static(root, evil, &req).status, 403, "{evil}");
        }
    }
}
