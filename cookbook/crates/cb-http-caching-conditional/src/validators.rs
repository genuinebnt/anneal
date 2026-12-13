//! The validators. A strong ETag is a quoted hash of the body. `Last-Modified` is the weaker date validator, and dates
//! are compared as parsed epoch seconds, never as strings. `If-None-Match` compares weakly (a `W/` prefix is
//! ignored), `If-Match` strongly, and `not_modified` decides a 304: `If-None-Match` wins over `If-Modified-Since`.

use axum::http::{HeaderMap, header};

use crate::sha256::{hex, sha256};
/// Strong ETag: quoted, hex of the first 8 bytes of SHA-256(body). Same bytes => same tag.
pub(crate) fn etag_of(body: &[u8]) -> String {
    format!("\"{}\"", hex(&sha256(body)[..8]))
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// Parse IMF-fixdate ("Sun, 06 Nov 1994 08:49:37 GMT") into epoch seconds.
pub(crate) fn parse_http_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    if p.len() != 6 || p[5] != "GMT" {
        return None;
    }
    let mon = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == p[2])? as i64
        + 1;
    // fixed widths and ranges: the client controls this text, and a huge year would overflow the arithmetic
    let field = |s: &str, width: usize, max: i64| -> Option<i64> {
        let digits = s.len() == width && s.bytes().all(|b| b.is_ascii_digit());
        s.parse().ok().filter(|&n| digits && n <= max)
    };
    let (day, year) = (field(p[1], 2, 31)?, field(p[3], 4, 9999)?);
    let mut time = p[4].split(':');
    let hour = field(time.next()?, 2, 23)?;
    let minute = field(time.next()?, 2, 59)?;
    let second = field(time.next()?, 2, 60)?;
    if day == 0 || time.next().is_some() {
        return None;
    }
    Some(days_from_civil(year, mon, day) * 86400 + hour * 3600 + minute * 60 + second)
}

/// Weak comparison (RFC 9110 8.8.3.2) for If-None-Match: ignore the `W/` prefix; `*` matches anything.
pub(crate) fn inm_matches(header_value: &str, etag: &str) -> bool {
    header_value
        .split(',')
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == etag)
}

/// Strong comparison for If-Match: weak tags never match.
pub(crate) fn im_matches(header_value: &str, etag: &str) -> bool {
    header_value
        .split(',')
        .map(str::trim)
        .any(|t| t == "*" || (t == etag && !t.starts_with("W/")))
}

/// Should we answer 304? If-None-Match wins over If-Modified-Since when both are present.
pub(crate) fn not_modified(h: &HeaderMap, etag: &str, last_modified: Option<&str>) -> bool {
    if let Some(v) = h.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) {
        return inm_matches(v, etag);
    }
    match (
        h.get(header::IF_MODIFIED_SINCE)
            .and_then(|v| v.to_str().ok()),
        last_modified,
    ) {
        (Some(ims), Some(lm)) => {
            matches!((parse_http_date(ims), parse_http_date(lm)), (Some(a), Some(b)) if a >= b)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_as_seconds_since_1970() {
        assert_eq!(parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(
            parse_http_date("Thu, 29 Feb 2024 00:00:00 GMT"),
            Some(1_709_164_800)
        );
        assert_eq!(
            parse_http_date("Thu, 01 Jan 1970 00:00:00 UTC"),
            None,
            "only GMT"
        );
        assert_eq!(
            parse_http_date("Thu, 1 Jan 1970 00:00:00 GMT"),
            None,
            "two-digit day"
        );
    }

    #[test]
    fn if_none_match_is_weak_and_if_match_is_strong() {
        let tag = "\"abc\"";
        assert!(inm_matches("W/\"abc\"", tag));
        assert!(inm_matches("\"x\", \"abc\"", tag), "any tag in the list");
        assert!(!im_matches("W/\"abc\"", tag));
        assert!(im_matches("*", tag) && inm_matches("*", tag));
        assert_eq!(etag_of(b"x").len(), 18, "16 hex digits in quotes");
    }

    #[test]
    fn no_validator_means_send_the_body() {
        assert!(!not_modified(
            &HeaderMap::new(),
            "\"t\"",
            Some("Sun, 06 Nov 1994 08:49:37 GMT")
        ));
    }
}
