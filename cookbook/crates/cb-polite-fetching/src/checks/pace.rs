//! Pacing and stopping, one rule at a time: the gap, `Retry-After` on a whole host, the refusals that stop it, the
//! failure count, every spelling of a host, a huge wait that must not wrap round, and backoff that differs between
//! clients.

use crate::pace::{Go, Limits, Pace, Stop, Verdict};

pub(crate) const TEST_LIMITS: Limits = Limits {
    gap_ms: 1000,
    backoff_base_ms: 2000,
    backoff_cap_ms: 60_000,
    longest_wait_ms: 600_000,
    strikes: 4,
};

pub fn pace_checks() {
    let mut pace = Pace::new(TEST_LIMITS, 1);
    assert_eq!(pace.before("a.test", 0), Go::Now);
    assert_eq!(pace.after("a.test", 300, Some(200), None, 0), Verdict::Done);
    assert_eq!(pace.before("a.test", 300), Go::NotBefore(1300));
    assert_eq!(pace.before("a.test", 1300), Go::Now);
    assert_eq!(
        pace.before("b.test", 300),
        Go::Now,
        "another host has its own pace"
    );

    // Retry-After holds the whole host, and is never cut short
    assert_eq!(
        pace.after("a.test", 2000, Some(429), Some("30"), 0),
        Verdict::Retry
    );
    let Go::NotBefore(ready) = pace.before("a.test", 31_999) else {
        panic!("asked too soon")
    };
    assert!((32_000..=33_000).contains(&ready), "{ready}");
    // an answer that arrives later, with a shorter wait, does not bring the time forward
    pace.after("a.test", 2000, Some(200), None, 0);
    assert_eq!(pace.before("a.test", 2000), Go::NotBefore(ready));

    for status in [401, 403, 407, 451] {
        let mut pace = Pace::new(TEST_LIMITS, 1);
        assert_eq!(
            pace.after("a.test", 0, Some(status), None, 0),
            Verdict::StopHost(Stop::Refused(status))
        );
        // later answers and a long wait change nothing
        pace.after("a.test", 1, Some(200), None, 0);
        assert_eq!(
            pace.before("a.test", u64::MAX),
            Go::Stopped(Stop::Refused(status))
        );
    }
    let mut pace = Pace::new(TEST_LIMITS, 1);
    assert_eq!(
        pace.after("a.test", 0, Some(404), None, 0),
        Verdict::SkipPage
    );
    assert_eq!(
        pace.after("a.test", 0, Some(503), Some("3600"), 0),
        Verdict::StopHost(Stop::AsksTooMuch)
    );
    let mut pace = Pace::new(TEST_LIMITS, 1);
    assert_eq!(
        pace.after("a.test", 0, Some(429), Some("a while"), 0),
        Verdict::StopHost(Stop::UnreadableWait)
    );

    // failures in a row end the visit, and a success starts the count again
    let mut pace = Pace::new(TEST_LIMITS, 1);
    for status in [
        Some(500),
        None,
        Some(502),
        Some(200),
        Some(500),
        Some(504),
        Some(503),
    ] {
        assert_ne!(
            pace.after("a.test", 0, status, None, 0),
            Verdict::StopHost(Stop::KeptFailing),
            "{status:?}"
        );
    }
    assert_eq!(
        pace.after("a.test", 0, Some(429), None, 0),
        Verdict::StopHost(Stop::KeptFailing)
    );

    // a Retry-After is honoured whatever the status, and does not start the failure count again
    for status in [200, 204, 301, 302, 404, 408, 500, 507, 509, 520, 529] {
        let mut pace = Pace::new(TEST_LIMITS, 1);
        pace.after("a.test", 0, Some(503), None, 0);
        pace.after("a.test", 0, Some(status), Some("500"), 0);
        let Go::NotBefore(ready) = pace.before("a.test", 499_999) else {
            panic!("{status}: asked too soon")
        };
        assert!(ready >= 500_000, "{status}");
        assert!(pace.hosts["a.test"].strikes >= 1, "{status}");
        let mut pace = Pace::new(TEST_LIMITS, 1);
        assert_eq!(
            pace.after("a.test", 0, Some(status), Some("3600"), 0),
            Verdict::StopHost(Stop::AsksTooMuch),
            "{status}"
        );
    }
    // statuses that mean "not now" are failures without the header too
    for status in [408, 501, 507, 509, 520, 529] {
        let mut pace = Pace::new(TEST_LIMITS, 1);
        assert_eq!(
            pace.after("a.test", 0, Some(status), None, 0),
            Verdict::Retry,
            "{status}"
        );
    }
    // neither a missing page nor a success that asks for a wait wipes the count
    let mut pace = Pace::new(TEST_LIMITS, 1);
    for (status, header) in [
        (503, None),
        (503, None),
        (404, None),
        (200, Some("1")),
        (503, None),
    ] {
        pace.after("a.test", 0, Some(status), header, 0);
    }
    assert_eq!(
        pace.after("a.test", 0, Some(503), None, 0),
        Verdict::StopHost(Stop::KeptFailing)
    );

    // the first reason to stop is the one that is kept
    let mut pace = Pace::new(TEST_LIMITS, 1);
    pace.after("a.test", 0, Some(403), None, 0);
    pace.after("a.test", 1, Some(401), None, 0);
    assert_eq!(pace.before("a.test", 2), Go::Stopped(Stop::Refused(403)));
    // and no other spelling of the host gets round it
    for spelling in [
        "A.test",
        "a.TEST.",
        "a.test..",
        "a.test:80",
        "a.test:443",
        "a.test.:8080",
        "%61.test",
    ] {
        assert_eq!(
            pace.before(spelling, 2),
            Go::Stopped(Stop::Refused(403)),
            "{spelling}"
        );
    }
    assert_eq!(pace.before("b.test", 2), Go::Now);
    for bad in [
        "",
        ".",
        "a.test/x",
        "http://a.test",
        "user@a.test",
        " a.test",
        "a.test?x",
        "a.test\\x",
        "a.test:x",
    ] {
        assert_eq!(pace.before(bad, 2), Go::Stopped(Stop::BadHost), "{bad:?}");
        assert_eq!(
            pace.after(bad, 2, Some(200), None, 0),
            Verdict::StopHost(Stop::BadHost)
        );
    }

    // an enormous wait must not wrap round to "now", even with no limit on waiting
    let endless = Limits {
        longest_wait_ms: u64::MAX,
        ..TEST_LIMITS
    };
    for seed in 0..50 {
        let mut pace = Pace::new(endless, seed);
        pace.after("a.test", 5, Some(429), Some("99999999999999999999"), 0);
        assert_eq!(
            pace.before("a.test", 6),
            Go::NotBefore(u64::MAX),
            "seed {seed}"
        );
    }

    // backoff: never under the gap, never over the ceiling for that attempt, and not always the same
    let mut seen = std::collections::HashSet::new();
    for seed in 0..500 {
        let mut pace = Pace::new(TEST_LIMITS, seed * 2654435761);
        let mut now = 0;
        for attempt in 0..3 {
            assert_eq!(
                pace.after("a.test", now, Some(503), None, 0),
                Verdict::Retry
            );
            let Go::NotBefore(ready) = pace.before("a.test", now) else {
                panic!("no wait")
            };
            let ceiling = (2000u64 << attempt).min(60_000);
            assert!(
                ready - now >= 1000 && ready - now <= ceiling,
                "attempt {attempt}: {}",
                ready - now
            );
            if attempt == 2 {
                seen.insert(ready - now);
            }
            now = ready;
        }
    }
    assert!(
        seen.len() > 100,
        "the waits must differ between clients: {}",
        seen.len()
    );
    println!("pacing and stopping: ok");
}
