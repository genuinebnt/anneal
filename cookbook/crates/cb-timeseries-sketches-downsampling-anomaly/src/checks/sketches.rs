//! Checks for the two quantile sketches: DDSketch's relative error, exact merges and bucket cap, and t-digest's rank
//! error for a single digest and for one merged from 8 shards.

use crate::checks::Rng;
use crate::ddsketch::DdSketch;
use crate::tdigest::TDigest;

/// A distribution to draw test data from.
type Dist = Box<dyn Fn(&mut Rng) -> f64>;

fn exact_quantile(sorted: &[f64], q: f64) -> f64 {
    sorted[(q * (sorted.len() - 1) as f64).floor() as usize]
}
pub fn check_ddsketch(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    report.push(
        "\nDDSketch relative error vs exact quantiles (alpha = 1%), 200k values per distribution"
            .to_string(),
    );
    report.push(format!(
        "  {:<12} {:>8} {:>10} {:>12}",
        "data", "buckets", "max rel.err", "merged==single"
    ));
    let qs = [
        0.0, 0.001, 0.01, 0.1, 0.25, 0.5, 0.75, 0.9, 0.99, 0.999, 1.0,
    ];
    let dists: [(&str, Dist); 4] = [
        ("lognormal", Box::new(|r| (r.gauss() * 1.5 + 3.0).exp())),
        ("uniform", Box::new(|r| r.f64() * 1000.0)),
        (
            "mixed signs",
            Box::new(|r| {
                if r.chance(0.5) {
                    r.gauss() * 50.0
                } else {
                    -(r.gauss().abs() * 10.0)
                }
            }),
        ),
        (
            "with zeros",
            Box::new(|r| {
                if r.chance(0.3) {
                    0.0
                } else {
                    r.f64().powi(3) * 1e4
                }
            }),
        ),
    ];
    for (name, f) in &dists {
        let data: Vec<f64> = (0..200_000).map(|_| f(rng)).collect();
        let mut single = DdSketch::new(0.01, usize::MAX);
        let mut shards: Vec<DdSketch> = (0..8).map(|_| DdSketch::new(0.01, usize::MAX)).collect();
        for (i, &x) in data.iter().enumerate() {
            single.add(x);
            shards[(i * 7 + (x.abs() as usize)) % 8].add(x);
        }
        let mut merged = DdSketch::new(0.01, usize::MAX);
        shards.iter().for_each(|s| merged.merge(s));
        let mut sorted = data.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mut worst = 0.0f64;
        for &q in &qs {
            let (truth, est) = (exact_quantile(&sorted, q), single.quantile(q).unwrap());
            let rel = if truth == 0.0 {
                est.abs()
            } else {
                (est - truth).abs() / truth.abs()
            };
            worst = worst.max(rel);
            assert!(
                rel <= 0.01 * (1.0 + 1e-9),
                "{name} q={q}: est {est} truth {truth} rel {rel}"
            );
        }
        assert!(
            single.pos == merged.pos && single.neg == merged.neg && single.zeros == merged.zeros,
            "{name}: merge must equal the single sketch exactly"
        );
        report.push(format!(
            "  {name:<12} {:>8} {worst:>10.5} {:>12}",
            single.buckets(),
            "yes"
        ));
    }
    // bucket cap: the LOWEST buckets collapse. A positive quantile x_q keeps its guarantee while it is within `cap` bucket indices of the maximum,
    // index(max) - index(x_q) < cap: then there can never be `cap` occupied buckets above its own, so it is never merged upwards. This is a limit on
    // the VALUE RANGE max/x_q (about gamma^cap), not on q: too small a cap for heavy-tailed data loses even the median.
    let data: Vec<f64> = (0..200_000)
        .map(|_| (rng.gauss() * 2.0 + 3.0).exp())
        .collect();
    let mut sorted = data.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mut full = DdSketch::new(0.01, usize::MAX);
    data.iter().for_each(|&x| full.add(x));
    report.push(format!(
        "  bucket cap on heavy-tailed data (uncapped uses {} buckets):",
        full.buckets()
    ));
    for cap in [150usize, 600] {
        let mut capped = DdSketch::new(0.01, cap);
        data.iter().for_each(|&x| capped.add(x));
        assert!(capped.collapsed && capped.buckets() <= cap);
        let top = capped.index(sorted[sorted.len() - 1]);
        let mut line = format!("    cap {cap:>4}:");
        for q in [0.0001, 0.5, 0.9, 0.99, 0.999] {
            let (t, e) = (exact_quantile(&sorted, q), capped.quantile(q).unwrap());
            let rel = (e - t).abs() / t;
            let covered = ((top - capped.index(t)) as usize) < cap;
            assert!(
                !covered || rel <= 0.01 * (1.0 + 1e-9),
                "cap {cap} q={q}: inside the covered range but off by {rel}"
            );
            line += &format!(
                "  p{} {:.1}%{}",
                q * 100.0,
                100.0 * rel,
                if covered { "" } else { " (collapsed)" }
            );
        }
        report.push(line);
        if cap == 150 {
            let (t, e) = (exact_quantile(&sorted, 0.5), capped.quantile(0.5).unwrap());
            assert!(
                (e - t).abs() / t > 0.01,
                "150 buckets cannot span median..max here, so the median is lost"
            );
        } else {
            assert!(
                ((top - capped.index(exact_quantile(&sorted, 0.5))) as usize) < cap,
                "600 buckets reach down to the median (so the check above is not vacuous)"
            );
        }
    }
    report
}

fn rank_error(sorted: &[f64], est: f64, q: f64) -> f64 {
    let le = sorted.partition_point(|&x| x <= est) as f64 / sorted.len() as f64;
    let lt = sorted.partition_point(|&x| x < est) as f64 / sorted.len() as f64;
    if q >= lt && q <= le {
        0.0
    } else {
        (q - lt).abs().min((q - le).abs())
    }
}
pub fn check_tdigest(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    report.push("\nt-digest rank error (delta = 100), 200k values".to_string());
    report.push(format!(
        "  {:<10} {:>9} {:>14} {:>14} {:>10}",
        "data", "centroids", "max err (mid)", "max err (tail)", "merged (8)"
    ));
    let dists: [(&str, Dist); 3] = [
        ("lognormal", Box::new(|r| (r.gauss() * 1.5).exp())),
        ("uniform", Box::new(|r| r.f64())),
        (
            "bimodal",
            Box::new(|r| {
                if r.chance(0.5) {
                    r.gauss()
                } else {
                    100.0 + r.gauss() * 5.0
                }
            }),
        ),
    ];
    for (name, f) in &dists {
        let data: Vec<f64> = (0..200_000).map(|_| f(rng)).collect();
        let mut td = TDigest::new(100.0);
        let mut shards: Vec<TDigest> = (0..8).map(|_| TDigest::new(100.0)).collect();
        for (i, &x) in data.iter().enumerate() {
            td.add(x);
            shards[i % 8].add(x);
        }
        let mut merged = TDigest::new(100.0);
        shards.iter().for_each(|s| merged.merge(s));
        let mut sorted = data.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let (mut mid, mut tail, mut mid_m, mut tail_m) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for q in [0.001, 0.01, 0.05, 0.25, 0.5, 0.75, 0.95, 0.99, 0.999] {
            let (e1, e2) = (
                rank_error(&sorted, td.quantile(q), q),
                rank_error(&sorted, merged.quantile(q), q),
            );
            if (0.05..=0.95).contains(&q) {
                mid = mid.max(e1);
                mid_m = mid_m.max(e2);
            } else {
                tail = tail.max(e1);
                tail_m = tail_m.max(e2);
            }
        }
        td.compress();
        merged.compress();
        report.push(format!(
            "  {name:<10} {:>9} {mid:>14.5} {tail:>14.5} {:>10.5}",
            td.cents.len(),
            mid_m.max(tail_m)
        ));
        assert!(
            td.cents.len() < 200 && merged.cents.len() < 300,
            "centroid count stays O(delta)"
        );
        assert!(
            mid < 0.01 && tail < 0.002,
            "{name}: single digest rank errors {mid} {tail}"
        );
        assert!(
            mid_m < 0.012 && tail_m < 0.003,
            "{name}: merged digest rank errors {mid_m} {tail_m}"
        );
    }
    report
}
