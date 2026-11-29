//! A pretend site on a pretend clock, visited 2000 times with random answers. The checks look only at what the site
//! saw: no disallowed path, no gap too short, no request before the wait it asked for, nothing after a 403.

use crate::checks::pace::TEST_LIMITS;
use crate::checks::random;
use crate::pace::{Go, Pace, Verdict};
use crate::robots::parse_robots;

/// Crawls a pretend site on a pretend clock and checks what the site saw.
pub fn simulated_visits() {
    let robots = parse_robots(b"User-agent: *\nDisallow: /private\n", "docbot");
    let paths: Vec<String> = (0..30)
        .map(|i| {
            if i % 5 == 0 {
                format!("/private/{i}")
            } else {
                format!("/page/{i}")
            }
        })
        .collect();
    let mut endings = [0u32; 2];
    for run in 0..2000u64 {
        let mut seed = run * 31 + 1;
        let mut pace = Pace::new(TEST_LIMITS, run);
        let mut now = 0;
        // what the pretend site saw: (time of the request, status, wait it asked for, path)
        let mut seen: Vec<(u64, u16, u64, &str)> = Vec::new();
        let mut stopped = false;
        'pages: for path in paths.iter().filter(|p| robots.allows(p)) {
            loop {
                match pace.before("a.test", now) {
                    Go::NotBefore(at) => now = at,
                    Go::Stopped(_) => {
                        stopped = true;
                        break 'pages;
                    }
                    Go::Now => {
                        let status = [200, 200, 200, 200, 200, 200, 404, 429, 503, 500, 403]
                            [random(&mut seed, 11)];
                        let asked = if status == 429 {
                            random(&mut seed, 20) as u64
                        } else {
                            0
                        };
                        seen.push((now, status, asked * 1000, path));
                        let header = (status == 429).then(|| asked.to_string());
                        now += random(&mut seed, 500) as u64; // the answer takes a while
                        if pace.after("a.test", now, Some(status), header.as_deref(), 0)
                            != Verdict::Retry
                        {
                            break;
                        }
                    }
                }
            }
        }
        assert!(
            seen.iter().all(|s| !s.3.starts_with("/private")),
            "run {run}: asked for a disallowed page"
        );
        for pair in seen.windows(2) {
            assert!(
                pair[1].0 - pair[0].0 >= TEST_LIMITS.gap_ms,
                "run {run}: requests too close"
            );
            assert!(
                pair[1].0 - pair[0].0 >= pair[0].2,
                "run {run}: came back before the time asked"
            );
            assert_ne!(pair[0].1, 403, "run {run}: asked again after a refusal");
        }
        endings[usize::from(stopped)] += 1;
    }
    assert!(
        endings.iter().all(|n| *n > 50),
        "both endings must happen: {endings:?}"
    );
    println!("2000 simulated visits: ok");
}
