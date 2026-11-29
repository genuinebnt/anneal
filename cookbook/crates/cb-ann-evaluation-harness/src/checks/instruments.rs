//! Checks on the measuring instruments themselves: hand-computed cases, metamorphic properties on random answers, ties,
//! and the Pareto function against an O(n^2) oracle.

use std::collections::HashSet;

use crate::Rng;
use crate::data::{Hits, Mat, clusters, exact_topk, l2, sort_hits};
use crate::difficulty::lid_mle;
use crate::metrics::{
    Point, approx_ratio, distance_recall, dominates, id_recall, pareto, percentile,
};

pub fn test_metrics_by_hand() {
    // truth ids 1,2,3,4 at squared distances 1,4,9,16
    let truth: Hits = vec![(1.0, 1), (4.0, 2), (9.0, 3), (16.0, 4)];
    assert_eq!(id_recall(&[1, 2, 3, 4], &[1, 2, 3, 4]), 1.0);
    assert_eq!(id_recall(&[4, 9, 1, 8], &[1, 2, 3, 4]), 0.5);
    assert_eq!(
        id_recall(&[1, 1, 1, 1], &[1, 2, 3, 4]),
        0.25,
        "duplicates count once"
    );
    assert_eq!(id_recall(&[], &[1, 2, 3, 4]), 0.0);
    // distance recall: id 7 is a tie with the 4th neighbour and counts; id 8 is farther and does not
    let got: Hits = vec![(1.0, 1), (4.0, 2), (16.0, 7), (25.0, 8)];
    assert_eq!(distance_recall(&got, &truth, 0.0), 0.75);
    assert_eq!(id_recall(&[1, 2, 7, 8], &[1, 2, 3, 4]), 0.5);
    assert_eq!(
        distance_recall(&vec![(1.0, 1), (1.0, 1), (1.0, 1)], &truth, 0.0),
        0.25,
        "duplicates count once"
    );
    // ratio on true distances: (1/1 + 2/2 + 4/3 + 5/4) / 4
    assert!((approx_ratio(&got, &truth) - (1.0 + 1.0 + 4.0 / 3.0 + 5.0 / 4.0) / 4.0).abs() < 1e-12);
    assert_eq!(approx_ratio(&truth, &truth), 1.0);
    // a short answer has a perfect ratio: this is why `missing` is reported too
    assert_eq!(approx_ratio(&truth[..1].to_vec(), &truth), 1.0);
    assert_eq!(distance_recall(&truth[..1].to_vec(), &truth, 0.0), 0.25);
    // zero true distance
    assert_eq!(approx_ratio(&vec![(0.0, 5)], &vec![(0.0, 6)]), 1.0);
    // nearest-rank percentiles of 1..=100 and of a small sample
    let v: Vec<f64> = (1..=100).map(|x| x as f64).collect();
    for (p, want) in [
        (50.0, 50.0),
        (95.0, 95.0),
        (99.0, 99.0),
        (100.0, 100.0),
        (0.5, 1.0),
    ] {
        assert_eq!(percentile(&v, p), want, "p{p}");
    }
    let s = [10.0, 20.0, 30.0, 1000.0];
    assert_eq!(
        (
            percentile(&s, 50.0),
            percentile(&s, 75.0),
            percentile(&s, 99.0)
        ),
        (20.0, 30.0, 1000.0)
    );
    // LID of radii that grow like count^(1/m) is close to m (the k-th point itself contributes ln 1 = 0)
    for m in [2.0f64, 5.0] {
        let r: Vec<f64> = (1..=2000).map(|i| (i as f64).powf(1.0 / m)).collect();
        assert!(
            (lid_mle(&r) - m).abs() < 0.02 * m,
            "LID of a perfect {m}-dim growth law: {}",
            lid_mle(&r)
        );
    }
}

pub fn test_metamorphic(rng: &mut Rng) {
    for _ in 0..2000 {
        let n = 5 + rng.below(60);
        let k = 1 + rng.below(n.min(12));
        // coarse distances on purpose: many ties
        let all: Hits = (0..n as u32).map(|i| (rng.below(8) as f32, i)).collect();
        let mut sorted = all.clone();
        sort_hits(&mut sorted);
        let truth: Hits = sorted[..k].to_vec();
        let tids: Vec<u32> = truth.iter().map(|h| h.1).collect();
        // a random answer of k distinct items
        let mut perm = all.clone();
        for i in 0..k {
            let j = i + rng.below(n - i);
            perm.swap(i, j);
        }
        let mut got: Hits = perm[..k].to_vec();
        let ids = |h: &Hits| h.iter().map(|x| x.1).collect::<Vec<_>>();
        let (r0, d0, a0) = (
            id_recall(&ids(&got), &tids),
            distance_recall(&got, &truth, 0.0),
            approx_ratio(&got, &truth),
        );
        assert!(
            d0 >= r0,
            "every true id is within the k-th distance, so distance recall dominates id recall"
        );
        assert!(
            a0 >= 1.0 - 1e-12,
            "no answer can be closer than the exact one"
        );
        // order does not matter
        let mut shuffled = got.clone();
        shuffled.reverse();
        assert_eq!(
            (
                id_recall(&ids(&shuffled), &tids),
                distance_recall(&shuffled, &truth, 0.0),
                approx_ratio(&shuffled, &truth)
            ),
            (r0, d0, a0)
        );
        // replace wrong answers by missing true ones, one at a time: nothing gets worse, and we end at 1.0
        let (mut prev_r, mut prev_d, mut prev_a) = (r0, d0, a0);
        loop {
            let have: HashSet<u32> = got.iter().map(|h| h.1).collect();
            let Some(&missing) = truth.iter().find(|t| !have.contains(&t.1)) else {
                break;
            };
            let wrong = got
                .iter()
                .position(|g| !tids.contains(&g.1))
                .expect("k items, one true one missing, so one is wrong");
            got[wrong] = missing;
            let (r, d, a) = (
                id_recall(&ids(&got), &tids),
                distance_recall(&got, &truth, 0.0),
                approx_ratio(&got, &truth),
            );
            assert!(
                r > prev_r && d >= prev_d && a <= prev_a + 1e-12,
                "adding an exact result made a metric worse"
            );
            (prev_r, prev_d, prev_a) = (r, d, a);
        }
        assert_eq!((prev_r, prev_d), (1.0, 1.0));
    }
}

/// Returns the id recall the tie-breaking exact index scores.
pub fn test_ties(rng: &mut Rng) -> f64 {
    // every vector stored 4 times: a different but equally good answer set exists for almost every query
    let base = clusters(200, 8, 5, 2.0, 1.0, rng);
    let data = Mat {
        n: 800,
        dim: 8,
        v: base.v.repeat(4),
    };
    let q = clusters(20, 8, 5, 2.0, 1.0, rng);
    let (mut idr, mut dr) = (0.0, 0.0);
    for i in 0..q.n {
        let truth = exact_topk(q.row(i), &data, 10);
        // an equally exact index that breaks ties by LARGEST id
        let mut other: Hits = (0..data.n)
            .map(|j| (l2(q.row(i), data.row(j)), j as u32))
            .collect();
        other.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        other.truncate(10);
        idr += id_recall(
            &other.iter().map(|h| h.1).collect::<Vec<_>>(),
            &truth.iter().map(|h| h.1).collect::<Vec<_>>(),
        ) / q.n as f64;
        let d = distance_recall(&other, &truth, 0.0);
        assert_eq!(
            d, 1.0,
            "an exact index must score 1.0 whatever its tie-break"
        );
        dr += d / q.n as f64;
    }
    println!(
        "ties (each vector stored 4x): an exact index with another tie-break scores id recall {idr:.3} but distance recall {dr:.3}"
    );
    assert!(idr < 0.9);
    idr
}

pub fn test_pareto(rng: &mut Rng) {
    for _ in 0..3000 {
        let n = rng.below(25);
        let pts: Vec<Point> = (0..n)
            .map(|i| Point {
                label: i.to_string(),
                recall: rng.below(6) as f64 / 5.0,
                cost: rng.below(6) as f64,
            })
            .collect();
        let front = pareto(&pts);
        // oracle: non-dominated, keeping the first of identical points
        let want: HashSet<usize> = (0..n)
            .filter(|&i| !(0..n).any(|j| dominates(&pts[j], &pts[i])))
            .filter(|&i| {
                !(0..i).any(|j| pts[j].recall == pts[i].recall && pts[j].cost == pts[i].cost)
            })
            .collect();
        assert_eq!(
            front.iter().copied().collect::<HashSet<_>>(),
            want,
            "{pts:?}"
        );
        for w in front.windows(2) {
            assert!(
                pts[w[0]].cost < pts[w[1]].cost && pts[w[0]].recall < pts[w[1]].recall,
                "frontier must rise strictly in both"
            );
        }
    }
}
