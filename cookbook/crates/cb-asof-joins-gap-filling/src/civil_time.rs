//! Civil time with plain integers: days to y/m/d and back (Howard Hinnant's algorithms), a US-style DST rule, and
//! local-to-UTC conversion that reports GAPS (local times that never happen) and FOLDS (local times that happen twice).
//! A local day is 23, 24 or 25 hours long.

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}
pub(crate) fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7) // 0 = Sunday (1970-01-01 was a Thursday)
}
fn nth_sunday(y: i64, m: i64, n: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    first + (7 - weekday(first)) % 7 + 7 * (n - 1)
}
const STD: i64 = -5 * 3600;
const DST: i64 = -4 * 3600;
/// US-style rule: DST from the 2nd Sunday of March 02:00 standard (= 07:00 UTC) to the 1st Sunday of November 02:00 daylight (= 06:00 UTC).
pub(crate) fn dst_bounds_utc(y: i64) -> (i64, i64) {
    (
        nth_sunday(y, 3, 2) * 86400 + 7 * 3600,
        nth_sunday(y, 11, 1) * 86400 + 6 * 3600,
    )
}
pub(crate) fn offset_at(utc: i64) -> i64 {
    let (y, _, _) = civil_from_days(utc.div_euclid(86400));
    let (s, e) = dst_bounds_utc(y);
    if utc >= s && utc < e { DST } else { STD }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Resolve {
    Earliest,
    Latest,
}
#[derive(Debug, PartialEq)]
pub(crate) enum LocalError {
    Gap,
}
/// UTC instants whose local wall-clock reading is `local` (0 = gap, 1 = normal, 2 = fold), ascending.
pub(crate) fn local_candidates(local: i64) -> Vec<i64> {
    let mut v: Vec<i64> = [STD, DST]
        .into_iter()
        .map(|off| local - off)
        .filter(|&u| offset_at(u) == local - u)
        .collect();
    v.sort();
    v
}
pub(crate) fn local_to_utc(local: i64, r: Resolve) -> Result<i64, LocalError> {
    let c = local_candidates(local);
    match (c.first(), c.last(), r) {
        (None, ..) => Err(LocalError::Gap),
        (Some(&a), _, Resolve::Earliest) => Ok(a),
        (_, Some(&b), Resolve::Latest) => Ok(b),
        _ => unreachable!(),
    }
}
pub(crate) fn local_day_start_utc(day: i64) -> i64 {
    local_to_utc(day * 86400, Resolve::Earliest).expect("midnight exists in this zone")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_day_zero_and_a_thursday() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(0), 4);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
    }

    #[test]
    fn a_normal_local_time_has_one_utc_instant() {
        let noon = days_from_civil(2024, 6, 1) * 86400 + 12 * 3600;
        assert_eq!(local_candidates(noon), vec![noon - DST]);
        assert_eq!(
            local_to_utc(noon, Resolve::Earliest),
            local_to_utc(noon, Resolve::Latest)
        );
    }
}
