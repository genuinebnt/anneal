//! Certificate time: UTCTime (two-digit years, pivot at 50) and GeneralizedTime, to and from Unix seconds, with the
//! civil-date arithmetic done by hand.

use crate::der::Der;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
/// UTCTime (YY: 50..99 -> 19YY, else 20YY, per RFC 5280) or GeneralizedTime to Unix seconds.
pub(crate) fn time_to_unix(d: &Der) -> Option<i64> {
    let (s, full) = match d {
        Der::UtcTime(s) => (s.as_str(), false),
        Der::GenTime(s) => (s.as_str(), true),
        _ => return None,
    };
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, rest) = if full {
        (n(0, 4)?, 4)
    } else {
        let yy = n(0, 2)?;
        (if yy >= 50 { 1900 + yy } else { 2000 + yy }, 2)
    };
    let (mo, da, h, mi, se) = (
        n(rest, rest + 2)?,
        n(rest + 2, rest + 4)?,
        n(rest + 4, rest + 6)?,
        n(rest + 6, rest + 8)?,
        n(rest + 8, rest + 10)?,
    );
    if !(1..=12).contains(&mo) || !(1..=31).contains(&da) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + se)
}
pub(crate) fn utc(y: i64, mo: i64, d: i64) -> i64 {
    days_from_civil(y, mo, d) * 86400
}
pub(crate) fn fmt_time(t: i64) -> String {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}
pub(crate) fn der_time(t: i64) -> Der {
    let s = fmt_time(t).replace(['-', ' ', ':'], "");
    let year: i64 = s[..4].parse().unwrap();
    if (1950..2050).contains(&year) {
        Der::UtcTime(format!("{}Z", &s[2..14]))
    } else {
        Der::GenTime(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utctime_covers_1950_to_2049_and_generalized_time_the_rest() {
        assert!(matches!(der_time(utc(2049, 12, 31)), Der::UtcTime(s) if s == "491231000000Z"));
        assert!(matches!(der_time(utc(1950, 1, 1)), Der::UtcTime(s) if s == "500101000000Z"));
        assert!(matches!(der_time(utc(2050, 1, 1)), Der::GenTime(s) if s == "20500101000000Z"));
    }

    #[test]
    fn times_round_trip_through_der() {
        for t in [0, 951_868_800, utc(2049, 6, 1) + 59, utc(2100, 2, 28)] {
            assert_eq!(time_to_unix(&der_time(t)), Some(t), "{}", fmt_time(t));
        }
    }
}
