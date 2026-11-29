//! Aggregation over a time range: buckets of `step`, the seven aggregates (rate treats a drop as a counter reset), the
//! staleness marker, and the instant-vector lookback rule.

use crate::codec::is_stale;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Agg {
    Sum,
    Avg,
    Min,
    Max,
    Count,
    Last,
    Rate,
}
pub(crate) const AGGS: [Agg; 7] = [
    Agg::Sum,
    Agg::Avg,
    Agg::Min,
    Agg::Max,
    Agg::Count,
    Agg::Last,
    Agg::Rate,
];

/// Aggregate non-stale, time-ordered points. Rate = counter-reset-aware increase / elapsed time (needs 2 points).
fn aggregate(agg: Agg, pts: &[(i64, f64)]) -> Option<f64> {
    let (first, last) = (pts.first()?, pts.last()?);
    Some(match agg {
        Agg::Sum => pts.iter().fold(0.0, |a, p| a + p.1),
        Agg::Avg => pts.iter().fold(0.0, |a, p| a + p.1) / pts.len() as f64,
        Agg::Min => pts.iter().fold(f64::INFINITY, |a, p| a.min(p.1)),
        Agg::Max => pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.1)),
        Agg::Count => pts.len() as f64,
        Agg::Last => last.1,
        Agg::Rate => {
            if pts.len() < 2 || last.0 == first.0 {
                return None;
            }
            let inc: f64 = pts
                .windows(2)
                .map(|w| {
                    if w[1].1 >= w[0].1 {
                        w[1].1 - w[0].1
                    } else {
                        w[1].1
                    }
                })
                .sum(); // drop = reset to 0
            inc / (last.0 - first.0) as f64
        }
    })
}
/// Buckets [start + k*step, start + (k+1)*step) for k while the bucket start < end.
pub(crate) fn downsample(
    raw: &[(i64, u64)],
    start: i64,
    end: i64,
    step: i64,
    agg: Agg,
) -> Vec<(i64, f64)> {
    let mut out = vec![];
    let mut b = start;
    while b < end {
        let in_bucket: Vec<(i64, u64)> = raw
            .iter()
            .copied()
            .filter(|&(t, _)| t >= b && t < b + step)
            .collect();
        let went_stale = agg == Agg::Last && in_bucket.last().is_some_and(|&(_, v)| is_stale(v));
        let live: Vec<(i64, f64)> = in_bucket
            .iter()
            .filter(|&&(_, v)| !is_stale(v))
            .map(|&(t, v)| (t, f64::from_bits(v)))
            .collect();
        if !went_stale && let Some(x) = aggregate(agg, &live) {
            out.push((b, x));
        }
        b += step;
    }
    out
}
/// Instant-vector lookback: newest sample in (t - lookback, t]; none if it is a stale marker.
pub(crate) fn eval_at(raw: &[(i64, u64)], t: i64, lookback: i64) -> Option<f64> {
    let &(_, v) = raw
        .iter()
        .rev()
        .find(|&&(ts, _)| ts <= t && ts > t - lookback)?;
    (!is_stale(v)).then(|| f64::from_bits(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::STALE;

    #[test]
    fn rate_needs_two_points_and_counts_a_drop_as_a_reset() {
        assert_eq!(aggregate(Agg::Rate, &[(0, 5.0)]), None);
        // 10 -> 20 is +10, 20 -> 4 is a reset (+4)
        assert_eq!(
            aggregate(Agg::Rate, &[(0, 10.0), (10, 20.0), (20, 4.0)]),
            Some(14.0 / 20.0)
        );
    }

    #[test]
    fn buckets_are_half_open_and_empty_buckets_are_skipped() {
        let raw = [
            (0, 1.0f64.to_bits()),
            (10, 2.0f64.to_bits()),
            (30, 3.0f64.to_bits()),
        ];
        assert_eq!(
            downsample(&raw, 0, 40, 10, Agg::Sum),
            [(0, 1.0), (10, 2.0), (30, 3.0)]
        );
        assert_eq!(
            downsample(&raw, 0, 40, 20, Agg::Count),
            [(0, 2.0), (20, 1.0)]
        );
    }

    #[test]
    fn lookback_ends_at_a_stale_marker() {
        let raw = [(0, 7.0f64.to_bits()), (5, STALE)];
        assert_eq!(eval_at(&raw, 4, 10), Some(7.0));
        assert_eq!(eval_at(&raw, 6, 10), None);
        assert_eq!(eval_at(&raw, 20, 10), None, "outside the lookback window");
    }
}
