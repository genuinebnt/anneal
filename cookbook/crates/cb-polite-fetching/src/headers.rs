//! The two headers a polite client handles. `Retry-After` comes in: a number of seconds, or a date in the one HTTP
//! form this reads. `User-Agent` goes out: a name robots.txt can match, and a page that says how to reach you.

/// Days from 1 January 1970 to the given date.
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Reads `Sun, 06 Nov 1994 08:49:37 GMT` as seconds since 1970. The weekday name is not checked.
pub(crate) fn http_date(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let shape = b"aaa, 00 aaa 0000 00:00:00 GMT";
    let fits = b.len() == shape.len()
        && b.iter().zip(shape).all(|(c, want)| match want {
            b'0' => c.is_ascii_digit(),
            b'a' => c.is_ascii_alphabetic(),
            other => c == other,
        });
    if !fits {
        return None;
    }
    let number = |from: usize, to: usize| text[from..to].parse::<i64>().ok();
    let months = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let at = (0..12).find(|m| months[m * 3..m * 3 + 3] == text[8..11])?;
    let (day, year) = (number(5, 7)?, number(12, 16)?);
    let (hour, minute, second) = (number(17, 19)?, number(20, 22)?, number(23, 25)?);
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(days_from_civil(year, at as i64 + 1, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// How long the header asks us to wait, in milliseconds. `None` means it cannot be read.
/// `now` is the time in seconds since 1970, best taken from the answer's own `Date` header.
pub(crate) fn retry_after_ms(value: &str, now: i64) -> Option<u64> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        // too many digits to hold still means "a very long time"
        return Some(
            value
                .parse::<u64>()
                .unwrap_or(u64::MAX)
                .saturating_mul(1000),
        );
    }
    let seconds = http_date(value)?.saturating_sub(now).max(0);
    Some((seconds as u64).saturating_mul(1000))
}

/// `docbot/1.0 (+https://example.org/bot)`: the name `robots.txt` can use, and a page that says how to reach you.
pub(crate) fn user_agent(token: &str, version: &str, contact: &str) -> Option<String> {
    let token_ok = !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'-' || b == b'_');
    let clean = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_graphic() && b != b'(' && b != b')')
    };
    (token_ok && clean(version) && clean(contact))
        .then(|| format!("{token}/{version} (+{contact})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weekday_name_is_not_checked() {
        assert_eq!(
            http_date("Xyz, 06 Nov 1994 08:49:37 GMT"),
            http_date("Sun, 06 Nov 1994 08:49:37 GMT")
        );
    }

    #[test]
    fn a_date_in_the_past_means_no_wait() {
        assert_eq!(
            retry_after_ms("Thu, 01 Jan 1970 00:00:00 GMT", 1_000),
            Some(0)
        );
    }

    #[test]
    fn brackets_in_the_version_would_break_the_comment() {
        assert_eq!(
            user_agent("docbot", "1(2)", "https://example.org/bot"),
            None
        );
        assert!(user_agent("doc_bot-x", "2.0", "mailto:bot@example.org").is_some());
    }
}
