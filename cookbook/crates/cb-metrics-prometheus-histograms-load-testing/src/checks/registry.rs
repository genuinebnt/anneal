//! The registry and exposition checks: hostile label values round-trip, the series cap loses no increment,
//! histogram lines are cumulative, `increase` survives a reset, and eight threads give exact totals. Then why a
//! scraped gauge misses a burst.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::thread;

use crate::Rng;
use crate::exposition::{
    OVERFLOW, Registry, escape, expose_histogram, increase, parse_exposition, parse_sample,
};
use crate::instruments::{Gauge, Histogram};

pub fn registry_test() {
    // random hostile label values survive exposition and parsing
    let alphabet = [
        'a', ' ', '"', '\\', '\n', '\r', '{', '}', ',', '=', 'n', 'é', '#',
    ];
    let mut r = Rng(2);
    for _ in 0..500 {
        let reg = Registry::new(1000);
        let mut want = BTreeMap::new();
        for _ in 0..8 {
            let mut word = || {
                (0..r.next() % 9)
                    .map(|_| alphabet[(r.next() % alphabet.len() as u64) as usize])
                    .collect::<String>()
            };
            let (a, b) = (word(), word());
            let n = r.next() % 1000;
            reg.counter(
                "requests_total",
                "help with \\ and\nnewline \"quotes\"",
                &[("path", &a), ("agent", &b)],
            )
            .add(n);
            *want
                .entry((
                    "requests_total".to_string(),
                    vec![("agent".to_string(), b), ("path".to_string(), a)],
                ))
                .or_insert(0.0) += n as f64;
        }
        assert_eq!(parse_exposition(&reg.expose()), want);
    }
    assert_eq!(escape("a\\b\"c\nd", true), r#"a\\b\"c\nd"#);
    assert!(
        parse_sample("x{a=\"unterminated} 1").is_none()
            && parse_sample("1x 2").is_none()
            && parse_sample("x{a=\"\\q\"} 1").is_none()
    );

    // cardinality limit: a user-id label cannot grow the registry without bound, and no increment is lost
    let reg = Registry::new(50);
    (0..10_000).for_each(|u| {
        reg.counter("logins_total", "by user", &[("user", &u.to_string())])
            .add(1)
    });
    let parsed = parse_exposition(&reg.expose());
    assert_eq!(parsed.len(), 51);
    assert_eq!(parsed.values().sum::<f64>(), 10_000.0);
    assert_eq!(
        parsed[&(
            "logins_total".to_string(),
            vec![("user".to_string(), OVERFLOW.to_string())]
        )],
        9950.0
    );
    assert_eq!(reg.overflowed.get(), 9950);

    // histogram exposition: cumulative buckets, +Inf equals _count
    let h = Histogram::linear(10.0, 10.0, 3);
    [5.0, 10.0, 10.5, 29.0, 1000.0]
        .into_iter()
        .for_each(|v| h.observe(v));
    let parsed = parse_exposition(&expose_histogram("latency_ms", "request latency", &h));
    let bucket = |le: &str| {
        parsed[&(
            "latency_ms_bucket".to_string(),
            vec![("le".to_string(), le.to_string())],
        )]
    };
    assert_eq!(
        [bucket("10"), bucket("20"), bucket("30"), bucket("+Inf")],
        [2.0, 3.0, 4.0, 5.0],
        "le is inclusive"
    );
    assert_eq!(parsed[&("latency_ms_count".to_string(), vec![])], 5.0);
    assert_eq!(parsed[&("latency_ms_sum".to_string(), vec![])], 1054.5);
    assert_eq!(
        increase(&[100, 150, 170, 20, 60]),
        50 + 20 + 20 + 40,
        "a reset does not produce a negative rate"
    );

    // 8 threads on the shared instruments: exact totals
    let reg = Arc::new(Registry::new(10));
    let (hist, gauge) = (
        Arc::new(Histogram::exponential(1.0, 2.0, 12)),
        Arc::new(Gauge::default()),
    );
    let hs: Vec<_> = (0..8)
        .map(|t| {
            let (reg, hist, gauge) = (reg.clone(), hist.clone(), gauge.clone());
            thread::spawn(move || {
                let handle = reg.counter("hits_total", "hits", &[("shard", ["a", "b"][t % 2])]);
                for i in 0..20_000u64 {
                    handle.add(1);
                    hist.observe((i % 100) as f64);
                    gauge.add(if i % 2 == 0 { 3.0 } else { -1.0 });
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(
        parse_exposition(&reg.expose()).values().sum::<f64>(),
        160_000.0
    );
    assert_eq!(*hist.cumulative().last().unwrap(), 160_000);
    assert_eq!(
        hist.sum.get(),
        (0..20_000u64).map(|i| (i % 100) as f64).sum::<f64>() * 8.0,
        "integers are exact in f64"
    );
    assert_eq!(gauge.get(), 160_000.0);
    println!(
        "  500 hostile label sets round-tripped; 10000 user labels capped at 50 series + overflow; 8-thread totals exact"
    );
}

/// A tiny queue-depth sampler: why an average can hide a burst.
pub fn gauge_sampling_demo() {
    let mut queue: VecDeque<u32> = VecDeque::new();
    let (mut peak, mut sampled_peak) = (0, 0);
    for t in 0..10_000u32 {
        if t % 1000 == 500 {
            queue.extend(0..300); // a burst between two scrapes
        }
        peak = peak.max(queue.len());
        if t % 1000 == 0 {
            sampled_peak = sampled_peak.max(queue.len());
        }
        queue.pop_front();
    }
    assert_eq!((peak, sampled_peak), (300, 0));
    println!(
        "  a gauge scraped every 1000 ticks reported peak depth {sampled_peak}; the real peak was {peak}: record maxima or histograms too"
    );
}
