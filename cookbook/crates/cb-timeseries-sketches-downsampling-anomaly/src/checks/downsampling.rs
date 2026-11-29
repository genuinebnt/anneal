//! Checks for the downsampling methods: LTTB's greedy rule against a separate oracle, a lone spike always kept, and
//! the table of errors, peaks and envelope coverage on a sine, white noise and a spiky series.

use crate::checks::Rng;
use crate::downsample::{
    envelope_coverage, every_nth, lttb, lttb_bucket, minmax, reconstruction_error,
};

/// A test series: the value at index `i`, which may draw noise.
type Shape = Box<dyn Fn(usize, &mut Rng) -> f64>;

/// Oracle for LTTB's greedy rule, phrased as vertical distance from the chord (not as a triangle area): each pick lies in its bucket and no other
/// point of that bucket is farther from the line joining the previous pick to the average of the next bucket.
fn assert_lttb_greedy(data: &[(f64, f64)], kept: &[usize], threshold: usize) {
    let n = data.len();
    assert_eq!(kept.len(), threshold);
    assert!(
        kept[0] == 0 && kept[threshold - 1] == n - 1 && kept.windows(2).all(|w| w[0] < w[1]),
        "lttb invariants"
    );
    for i in 0..threshold - 2 {
        let (lo, hi) = lttb_bucket(i, n, threshold);
        let (nlo, nhi) = lttb_bucket(i + 1, n, threshold);
        let next = &data[nlo..nhi];
        let (cx, cy) = (
            next.iter().map(|p| p.0).sum::<f64>() / next.len() as f64,
            next.iter().map(|p| p.1).sum::<f64>() / next.len() as f64,
        );
        let (ax, ay) = data[kept[i]];
        let dist = |j: usize| (data[j].1 - (ay + (cy - ay) * (data[j].0 - ax) / (cx - ax))).abs();
        let pick = kept[i + 1];
        let farthest = (lo..hi).map(dist).fold(0.0, f64::max);
        assert!(
            (lo..hi).contains(&pick),
            "pick {pick} outside bucket {lo}..{hi}"
        );
        assert!(
            dist(pick) >= farthest - 1e-9 * (1.0 + farthest),
            "bucket {i}: picked distance {} but {farthest} was available",
            dist(pick)
        );
    }
}
pub fn check_lttb_properties(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    // greedy rule on small random inputs with IRREGULAR x spacing and awkward n/threshold ratios
    for _ in 0..2000 {
        let n = 4 + rng.below(200) as usize;
        let threshold = 3 + rng.below(n as u64 - 3) as usize;
        let mut x = 0.0;
        let data: Vec<(f64, f64)> = (0..n)
            .map(|_| {
                x += 0.01 + rng.f64() * 5.0;
                (x, rng.gauss() * 10.0)
            })
            .collect();
        assert_lttb_greedy(&data, &lttb(&data, threshold), threshold);
    }
    // a lone spike (either sign) on a flat line is always kept: in its own bucket it is the only point off the chord
    let mut nth_hits = 0;
    for _ in 0..2000 {
        let n = 50 + rng.below(2000) as usize;
        let threshold = 3 + rng.below(40) as usize;
        let at = rng.below(n as u64) as usize;
        let mut data: Vec<(f64, f64)> = (0..n).map(|i| (i as f64, 0.0)).collect();
        data[at].1 = if rng.chance(0.5) { 40.0 } else { -40.0 };
        assert!(
            lttb(&data, threshold).contains(&at),
            "lone spike at {at} lost (n={n}, threshold={threshold})"
        );
        nth_hits += every_nth(n, threshold).contains(&at) as usize;
    }
    assert!(nth_hits < 400, "decimation only keeps a spike by luck");
    report.push(format!(
        "LTTB: farthest-from-chord rule on 2000 irregular inputs ok; lone spike kept 2000/2000 (every-nth: {nth_hits}/2000)\n"
    ));
    report
}
pub fn check_downsampling(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    let n = 20_000;
    let shapes: [(&str, Shape); 3] = [
        ("sine", Box::new(|i, _| (i as f64 / 400.0).sin() * 10.0)),
        ("noise", Box::new(|_, r| r.gauss())),
        (
            "spiky",
            Box::new(|i, r| {
                (i as f64 / 700.0).sin() * 5.0
                    + r.gauss() * 0.3
                    + if r.chance(0.002) { 40.0 } else { 0.0 }
            }),
        ),
    ];
    report.push(format!(
        "downsampling {n} points to ~200 (error = polyline reconstruction vs original; peaks = share of the 20 largest points kept)"
    ));
    report.push(format!(
        "  {:<6} {:<10} {:>7} {:>9} {:>9} {:>7} {:>9}",
        "shape", "method", "points", "max err", "mean err", "peaks", "envelope"
    ));
    for (name, f) in &shapes {
        let ys: Vec<f64> = (0..n).map(|i| f(i, rng)).collect();
        let data: Vec<(f64, f64)> = ys.iter().enumerate().map(|(i, &y)| (i as f64, y)).collect();
        let mut top: Vec<usize> = (0..n).collect();
        top.sort_by(|&a, &b| ys[b].abs().total_cmp(&ys[a].abs()));
        top.truncate(20);
        let methods: [(&str, Vec<usize>); 3] = [
            ("lttb", lttb(&data, 200)),
            ("minmax", minmax(&ys, 100)),
            ("every-nth", every_nth(n, 200)),
        ];
        let mut errs = vec![];
        for (m, kept) in &methods {
            let (linf, l1) = reconstruction_error(&data, kept);
            let peaks = top.iter().filter(|i| kept.binary_search(i).is_ok()).count();
            let envelope = envelope_coverage(&ys, kept, 100);
            report.push(format!(
                "  {name:<6} {m:<10} {:>7} {linf:>9.3} {l1:>9.3} {:>4}/20 {envelope:>9.3}",
                kept.len(),
                peaks
            ));
            errs.push((linf, l1, peaks, envelope));
        }
        let kept = &methods[0].1;
        assert_lttb_greedy(&data, kept, 200);
        // min/max keeps every bucket's extremes, hence the global extremes
        let mm = &methods[1].1;
        assert!(
            (errs[1].3 - 1.0).abs() < 1e-12,
            "{name}: min/max covers each of its 100 columns completely"
        );
        let (gmin, gmax) = (
            ys.iter().cloned().fold(f64::INFINITY, f64::min),
            ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(
            mm.iter().any(|&i| ys[i] == gmin) && mm.iter().any(|&i| ys[i] == gmax),
            "{name}: global extrema must survive min/max"
        );
        for b in 0..100 {
            let (lo, hi) = (b * n / 100, (b + 1) * n / 100);
            let bmax = ys[lo..hi].iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            assert!(
                mm.iter().any(|&i| i >= lo && i < hi && ys[i] == bmax),
                "bucket {b} max lost"
            );
        }
        if *name == "spiky" {
            // NOT "every spike": a bucket keeps one maximum, so a second spike in the same bucket can be dropped. The exact guarantee is that
            // a large positive peak is missing only if its bucket already shows one at least as tall. (Max error does not separate the methods
            // here: one dropped spike, under any method, costs about the full spike height.)
            for &i in top.iter().filter(|&&i| ys[i] > 0.0) {
                assert!(
                    mm.iter()
                        .any(|&j| j * 100 / n == i * 100 / n && ys[j] >= ys[i]),
                    "peak at {i} lost without a taller one in its bucket"
                );
            }
            assert!(
                errs[1].2 > errs[2].2,
                "min/max keeps more of the largest peaks than decimation"
            );
        }
        if *name != "sine" {
            assert!(
                errs[0].3 > 1.5 * errs[2].3,
                "{name}: lttb must draw far more of each column's range than every-nth"
            );
        }
        if *name == "spiky" {
            assert!(
                errs[0].2 > errs[2].2,
                "lttb keeps more of the largest peaks than decimation"
            );
        }
        if *name == "noise" {
            // The counterexample to "LTTB is more accurate": it selects outliers, and a line through outliers is far from the typical sample.
            let mean_abs =
                |kept: &[usize]| kept.iter().map(|&i| ys[i].abs()).sum::<f64>() / kept.len() as f64;
            assert!(
                mean_abs(kept) > 2.0 * mean_abs(&methods[2].1),
                "lttb picks are biased towards extremes"
            );
            assert!(
                errs[0].1 > 1.15 * errs[2].1,
                "on white noise lttb has WORSE mean error than every-nth"
            );
        }
    }
    report
}
