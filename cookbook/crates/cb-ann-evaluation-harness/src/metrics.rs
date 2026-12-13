//! The measuring instruments: id recall, distance-threshold recall, the approximation ratio, nearest-rank
//! percentiles, and the Pareto frontier of (recall, cost) points.

use std::collections::HashSet;

use crate::data::{Hits, sort_hits};

/// |returned ids intersect true ids| / |true|. Duplicate returned ids count once.
pub(crate) fn id_recall(got: &[u32], truth: &[u32]) -> f64 {
    let t: HashSet<u32> = truth.iter().copied().collect();
    let g: HashSet<u32> = got.iter().copied().collect();
    g.intersection(&t).count() as f64 / t.len() as f64
}

/// ann-benchmarks style: fraction of k filled by DISTINCT returned items no farther than the true k-th neighbour.
/// `got` must carry EXACT distances.
pub(crate) fn distance_recall(got: &Hits, truth: &Hits, eps: f32) -> f64 {
    let kth = truth.last().expect("non-empty truth").0;
    let mut seen = HashSet::new();
    let good = got
        .iter()
        .filter(|(d, id)| *d <= kth * (1.0 + eps) + eps * 1e-6 && seen.insert(*id))
        .count();
    good.min(truth.len()) as f64 / truth.len() as f64
}

/// Mean of dist(got_i)/dist(true_i) over the ranks that were returned (true distances, so sqrt of the squared ones).
/// A zero true distance counts as ratio 1 when matched exactly, and the rank is skipped otherwise (the ratio is undefined).
pub(crate) fn approx_ratio(got: &Hits, truth: &Hits) -> f64 {
    let mut g = got.clone();
    sort_hits(&mut g);
    let (mut sum, mut cnt) = (0.0f64, 0usize);
    for (a, b) in g.iter().zip(truth) {
        let (a, b) = ((a.0 as f64).sqrt(), (b.0 as f64).sqrt());
        if b > 0.0 {
            sum += a / b;
            cnt += 1;
        } else if a == 0.0 {
            sum += 1.0;
            cnt += 1;
        }
    }
    if cnt == 0 { 1.0 } else { sum / cnt as f64 }
}

/// Nearest-rank percentile: the smallest value with at least p% of the sample at or below it.
pub(crate) fn percentile(sorted: &[f64], p: f64) -> f64 {
    assert!(!sorted.is_empty() && p > 0.0 && p <= 100.0);
    // the small subtraction stops 99.0 * 100 / 100 = 99.00000000000001 from rounding up a whole rank
    let rank = (p * sorted.len() as f64 / 100.0 - 1e-9).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

#[derive(Clone, Debug)]
pub(crate) struct Point {
    /// Read only by `Debug`: the Pareto check prints the points when it fails.
    #[allow(dead_code)]
    pub(crate) label: String,
    pub(crate) recall: f64,
    /// lower is better
    pub(crate) cost: f64,
}

/// Indices of the non-dominated points (maximise recall, minimise cost), cheapest first. Of exact duplicates only the first is kept.
pub(crate) fn pareto(points: &[Point]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    // cheapest first; among equal cost the best recall first, so one forward sweep with a running maximum is enough
    order.sort_by(|&a, &b| {
        points[a]
            .cost
            .total_cmp(&points[b].cost)
            .then(points[b].recall.total_cmp(&points[a].recall))
            .then(a.cmp(&b))
    });
    let mut best = f64::NEG_INFINITY;
    order.retain(|&i| {
        let keep = points[i].recall > best;
        if keep {
            best = points[i].recall;
        }
        keep
    });
    order
}
pub(crate) fn dominates(a: &Point, b: &Point) -> bool {
    a.recall >= b.recall && a.cost <= b.cost && (a.recall > b.recall || a.cost < b.cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(recall: f64, cost: f64) -> Point {
        Point {
            label: String::new(),
            recall,
            cost,
        }
    }

    #[test]
    fn percentiles_of_one_sample_are_that_sample() {
        for p in [0.1, 50.0, 99.0, 100.0] {
            assert_eq!(percentile(&[7.0], p), 7.0);
        }
    }

    #[test]
    fn a_point_never_dominates_itself_and_the_frontier_drops_dominated_points() {
        let a = pt(0.9, 10.0);
        assert!(!dominates(&a, &a));
        let pts = [
            pt(0.5, 5.0),
            pt(0.9, 10.0),
            pt(0.8, 12.0),
            pt(0.9, 10.0),
            pt(1.0, 40.0),
        ];
        assert_eq!(
            pareto(&pts),
            vec![0, 1, 4],
            "0.8 at cost 12 is dominated, and the duplicate is dropped"
        );
    }

    #[test]
    fn distance_recall_forgives_a_tie_that_id_recall_punishes() {
        let truth: Hits = vec![(1.0, 0), (2.0, 1)];
        let tie: Hits = vec![(1.0, 0), (2.0, 9)];
        assert_eq!(id_recall(&[0, 9], &[0, 1]), 0.5);
        assert_eq!(distance_recall(&tie, &truth, 0.0), 1.0);
    }
}
