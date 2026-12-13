//! Downsampling for charts: draw 20,000 points with 200 and keep the shape.
//!
//! - [`lttb`] (Largest Triangle Three Buckets) keeps, in each bucket, the point farthest from the chord between the
//!   previous pick and the next bucket's average. It keeps the shape, not the smallest error.
//! - [`minmax`] keeps both extremes of every bucket, so a bucket's tallest spike can never vanish.
//! - [`every_nth`] is blind decimation, the baseline.
//!
//! [`reconstruction_error`] and [`envelope_coverage`] score a choice of points against the original series.

/// Index range of LTTB bucket `i`: the n-2 interior points split into threshold-2 buckets. Integer arithmetic, so no float rounding can drop a point.
pub(crate) fn lttb_bucket(i: usize, n: usize, threshold: usize) -> (usize, usize) {
    let edge = |j: usize| (j * (n - 2) / (threshold - 2) + 1).min(n);
    (edge(i), edge(i + 1))
}
/// Largest-Triangle-Three-Buckets. Returns indices of the kept points (length == threshold, increasing, includes first and last).
#[allow(clippy::needless_range_loop)] // `j` is the candidate index LTTB returns, not just a position in `data`
pub fn lttb(data: &[(f64, f64)], threshold: usize) -> Vec<usize> {
    let n = data.len();
    if threshold >= n || threshold < 3 {
        return (0..n).collect();
    }
    let mut out = vec![0];
    let mut a = 0usize;
    for i in 0..threshold - 2 {
        // average of the NEXT bucket (after the last real bucket that is just the final point)
        let (avg_lo, avg_hi) = lttb_bucket(i + 1, n, threshold);
        let cnt = (avg_hi - avg_lo) as f64;
        let (ax, ay) = data[avg_lo..avg_hi]
            .iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
        let (avg_x, avg_y) = (ax / cnt, ay / cnt);
        // current bucket: pick the point with the largest triangle area (a, candidate, avg)
        let (lo, hi) = lttb_bucket(i, n, threshold);
        let (px, py) = data[a];
        let mut best = (-1.0, lo);
        for j in lo..hi {
            let area =
                ((px - avg_x) * (data[j].1 - py) - (px - data[j].0) * (avg_y - py)).abs() * 0.5;
            if area > best.0 {
                best = (area, j);
            }
        }
        out.push(best.1);
        a = best.1;
    }
    out.push(n - 1);
    out
}
/// For each of `buckets` equal index ranges keep the indices of the minimum and the maximum (time ordered, deduplicated).
pub fn minmax(ys: &[f64], buckets: usize) -> Vec<usize> {
    let n = ys.len();
    let mut out = vec![];
    for b in 0..buckets {
        let (lo, hi) = (b * n / buckets, (b + 1) * n / buckets);
        if lo >= hi {
            continue;
        }
        let imin = (lo..hi).min_by(|&i, &j| ys[i].total_cmp(&ys[j])).unwrap();
        let imax = (lo..hi).max_by(|&i, &j| ys[i].total_cmp(&ys[j])).unwrap();
        let (a, c) = (imin.min(imax), imin.max(imax));
        out.push(a);
        if c != a {
            out.push(c);
        }
    }
    out
}
/// `k` evenly spaced indices from 0 to n - 1: blind decimation.
pub(crate) fn every_nth(n: usize, k: usize) -> Vec<usize> {
    (0..k).map(|i| i * (n - 1) / (k - 1)).collect()
}
/// Reconstruct the polyline through the kept points at every original x; return (max abs error, mean abs error).
pub(crate) fn reconstruction_error(data: &[(f64, f64)], kept: &[usize]) -> (f64, f64) {
    let (mut linf, mut sum) = (0.0f64, 0.0);
    let mut k = 0;
    for (i, &(x, y)) in data.iter().enumerate() {
        while k + 2 < kept.len() && kept[k + 1] < i {
            k += 1;
        }
        let (p, q) = (data[kept[k]], data[kept[(k + 1).min(kept.len() - 1)]]);
        let est = if q.0 == p.0 {
            p.1
        } else {
            p.1 + (q.1 - p.1) * (x - p.0) / (q.0 - p.0)
        };
        let e = (est - y).abs();
        linf = linf.max(e);
        sum += e;
    }
    (linf, sum / data.len() as f64)
}
/// Mean over `cols` pixel columns of the share of the true [min, max] range that the drawn polyline covers inside that column (1.0 = same vertical extent).
pub(crate) fn envelope_coverage(ys: &[f64], kept: &[usize], cols: usize) -> f64 {
    let n = ys.len();
    let mut k = 0;
    let mut sum = 0.0;
    for c in 0..cols {
        let (lo, hi) = (c * n / cols, (c + 1) * n / cols);
        let (mut tmin, mut tmax, mut dmin, mut dmax) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for i in lo..hi {
            while k + 2 < kept.len() && kept[k + 1] < i {
                k += 1;
            }
            let (p, q) = (kept[k], kept[k + 1]);
            // exact at the kept points themselves, interpolated in between
            let drawn = if i == q {
                ys[q]
            } else {
                ys[p] + (ys[q] - ys[p]) * (i as f64 - p as f64) / (q - p) as f64
            };
            (tmin, tmax) = (tmin.min(ys[i]), tmax.max(ys[i]));
            (dmin, dmax) = (dmin.min(drawn), dmax.max(drawn));
        }
        sum += if tmax > tmin {
            (dmax.min(tmax) - dmin.max(tmin)).max(0.0) / (tmax - tmin)
        } else {
            1.0
        };
    }
    sum / cols as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lttb_keeps_the_ends_and_exactly_threshold_points() {
        let data: Vec<(f64, f64)> = (0..100)
            .map(|i| (i as f64, (i as f64 / 7.0).sin()))
            .collect();
        let kept = lttb(&data, 10);
        assert_eq!(kept.len(), 10);
        assert_eq!((kept[0], kept[9]), (0, 99));
        assert!(kept.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn lttb_returns_everything_when_there_is_nothing_to_drop() {
        let data = [(0.0, 1.0), (1.0, 5.0), (2.0, 2.0)];
        assert_eq!(lttb(&data, 3), vec![0, 1, 2]);
        assert_eq!(
            lttb(&data, 2),
            vec![0, 1, 2],
            "a threshold below 3 keeps all points"
        );
    }

    #[test]
    fn minmax_keeps_both_extremes_of_each_bucket_in_time_order() {
        let ys = [3.0, 9.0, 1.0, 4.0, 6.0, 5.0];
        assert_eq!(minmax(&ys, 2), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_polyline_through_every_point_has_no_error_and_full_envelope() {
        let ys = [0.0, 2.0, -1.0, 5.0, 3.0];
        let data: Vec<(f64, f64)> = ys.iter().enumerate().map(|(i, &y)| (i as f64, y)).collect();
        let all: Vec<usize> = (0..ys.len()).collect();
        assert_eq!(reconstruction_error(&data, &all), (0.0, 0.0));
        assert_eq!(envelope_coverage(&ys, &all, 1), 1.0);
        assert_eq!(every_nth(5, 3), vec![0, 2, 4]);
    }
}
