//! Civil-date round trips, the DST gap and fold, and why a local day is not `ts - ts % 86400`.

use crate::civil_time::{
    LocalError, Resolve, civil_from_days, days_from_civil, dst_bounds_utc, local_candidates,
    local_day_start_utc, local_to_utc, offset_at, weekday,
};

pub fn test_time_zones() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    assert_eq!(days_from_civil(2000, 3, 1), 11017);
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    for z in (-800_000..800_000).step_by(37) {
        let (y, m, d) = civil_from_days(z);
        assert_eq!(days_from_civil(y, m, d), z);
    }
    assert_eq!(
        weekday(days_from_civil(2024, 3, 10)),
        0,
        "2024-03-10 is a Sunday"
    );
    let (s, e) = dst_bounds_utc(2024);
    assert_eq!(
        (s, e),
        (
            days_from_civil(2024, 3, 10) * 86400 + 7 * 3600,
            days_from_civil(2024, 11, 3) * 86400 + 6 * 3600
        )
    );
    // exhaustive over two years of hours/half-hours: local round trip is always among the candidates
    let (mut gaps, mut folds) = (0, 0);
    let (from, to) = (
        days_from_civil(2023, 1, 1) * 86400,
        days_from_civil(2025, 1, 1) * 86400,
    );
    let mut u = from;
    while u < to {
        let local = u + offset_at(u);
        let c = local_candidates(local);
        assert!(
            c.contains(&u),
            "{u} not recoverable from its own local time"
        );
        folds += (c.len() == 2) as u32 * (u % 3600 == 0) as u32;
        u += 1800;
    }
    // gap: local 02:30 on the spring-forward day does not exist; fold: 01:30 on the fall-back day happens twice
    let spring_gap = days_from_civil(2024, 3, 10) * 86400 + 2 * 3600 + 1800;
    let fall_fold = days_from_civil(2024, 11, 3) * 86400 + 3600 + 1800;
    assert_eq!(
        local_to_utc(spring_gap, Resolve::Earliest),
        Err(LocalError::Gap)
    );
    let (a, b) = (
        local_to_utc(fall_fold, Resolve::Earliest).unwrap(),
        local_to_utc(fall_fold, Resolve::Latest).unwrap(),
    );
    assert_eq!(b - a, 3600, "the two readings of 01:30 are one hour apart");
    gaps += (0..86400)
        .step_by(600)
        .filter(|s| local_candidates(days_from_civil(2024, 3, 10) * 86400 + s).is_empty())
        .count();
    assert_eq!(gaps, 6, "one hour of gap, sampled every 10 minutes");
    // local-day lengths over 2024
    let d0 = days_from_civil(2024, 1, 1);
    let lens: Vec<i64> = (d0..d0 + 366)
        .map(|d| local_day_start_utc(d + 1) - local_day_start_utc(d))
        .collect();
    let (short, long) = (
        lens.iter().filter(|&&l| l == 23 * 3600).count(),
        lens.iter().filter(|&&l| l == 25 * 3600).count(),
    );
    assert_eq!((short, long), (1, 1));
    assert_eq!(
        lens.iter().sum::<i64>(),
        366 * 86400,
        "23h + 25h cancel out over a year"
    );
    assert_eq!(
        lens[(days_from_civil(2024, 3, 10) - d0) as usize],
        23 * 3600
    );
    assert_eq!(
        lens[(days_from_civil(2024, 11, 3) - d0) as usize],
        25 * 3600
    );
    // pitfall 1: bucketing hourly data by UTC day vs by local day on the fall-back date
    let day = days_from_civil(2024, 11, 3);
    let (ls, le) = (local_day_start_utc(day), local_day_start_utc(day + 1));
    let hourly: Vec<i64> = (ls - 86400..le + 86400).step_by(3600).collect();
    let in_local = hourly.iter().filter(|&&t| t >= ls && t < le).count();
    let in_utc = hourly
        .iter()
        .filter(|&&t| t.div_euclid(86400) == day)
        .count();
    println!(
        "\ntime zones: on 2024-11-03 hourly samples per bucket: local day {in_local}, naive UTC day {in_utc}"
    );
    assert_eq!((in_local, in_utc), (25, 24));
    // pitfall 2: wall-clock time is not monotonic across the fold, so a series sorted by UTC looks out-of-order in local time
    let utc: Vec<i64> = (from..to).step_by(1800).collect();
    let local: Vec<i64> = utc.iter().map(|&u| u + offset_at(u)).collect();
    let backwards = local.windows(2).filter(|w| w[1] < w[0]).count();
    println!(
        "  wall-clock readings that go backwards in two years of half-hourly UTC samples: {backwards} (one per fall-back)"
    );
    assert_eq!(backwards, 2);
    println!(
        "  local-day lengths in 2024: 23h x{short}, 25h x{long}, 24h x{}; fold hours seen {folds}",
        lens.len() - short - long
    );
    println!("civil-date math, DST gap/fold resolution and local-day buckets: ok");
}
