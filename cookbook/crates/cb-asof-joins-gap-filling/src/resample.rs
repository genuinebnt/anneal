//! Resampling onto a regular grid: the mean of each bucket (NaN ignored), then a FILL rule for empty buckets: null,
//! zero, forward fill of bucket values, the last raw observation, or linear interpolation between neighbours inside the
//! window. The oracle computes the same thing straight from the definitions.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fill {
    Null,
    Zero,
    Ffill,   // carry the last non-empty BUCKET value forward
    LastObs, // last raw observation before the bucket (asof backward)
    Linear,  // interpolate between non-empty buckets inside the window
}
/// `series` is (ts, value) sorted by ts. Buckets [start + k*step, start + (k+1)*step) for bucket start < end.
pub(crate) fn resample(
    series: &[(i64, f64)],
    start: i64,
    end: i64,
    step: i64,
    fill: Fill,
) -> Vec<(i64, Option<f64>)> {
    let mut buckets: Vec<(i64, Option<f64>)> = vec![];
    let mut b = start;
    while b < end {
        let lo = series.partition_point(|p| p.0 < b);
        let hi = series.partition_point(|p| p.0 < b + step);
        let good: Vec<f64> = series[lo..hi]
            .iter()
            .map(|p| p.1)
            .filter(|v| !v.is_nan())
            .collect();
        buckets.push((
            b,
            (!good.is_empty()).then(|| good.iter().sum::<f64>() / good.len() as f64),
        ));
        b += step;
    }
    let snapshot = buckets.clone();
    let mut last: Option<f64> = None;
    for (i, (b, v)) in buckets.iter_mut().enumerate() {
        if v.is_some() {
            last = *v;
            continue;
        }
        *v = match fill {
            Fill::Null => None,
            Fill::Zero => Some(0.0),
            Fill::Ffill => last,
            Fill::LastObs => {
                let lo = series.partition_point(|p| p.0 < *b);
                series[..lo].iter().rev().map(|p| p.1).find(|x| !x.is_nan())
            }
            Fill::Linear => {
                let prev = snapshot[..i]
                    .iter()
                    .rev()
                    .find_map(|&(t, x)| x.map(|x| (t, x)));
                let next = snapshot[i + 1..]
                    .iter()
                    .find_map(|&(t, x)| x.map(|x| (t, x)));
                prev.zip(next).map(|((bp, vp), (bn, vn))| {
                    vp + (vn - vp) * ((*b - bp) as f64 / (bn - bp) as f64)
                })
            }
        };
    }
    buckets
}
pub(crate) fn resample_oracle(
    series: &[(i64, f64)],
    start: i64,
    end: i64,
    step: i64,
    fill: Fill,
) -> Vec<(i64, Option<f64>)> {
    let n = (0..).take_while(|k| start + k * step < end).count() as i64;
    let mean_of = |k: i64| {
        let vals: Vec<f64> = series
            .iter()
            .filter(|p| p.0 >= start + k * step && p.0 < start + (k + 1) * step && !p.1.is_nan())
            .map(|p| p.1)
            .collect();
        (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
    };
    (0..n)
        .map(|k| {
            let t = start + k * step;
            let v = mean_of(k).or_else(|| match fill {
                Fill::Null => None,
                Fill::Zero => Some(0.0),
                Fill::Ffill => (0..k).rev().find_map(mean_of),
                Fill::LastObs => series
                    .iter()
                    .rfind(|p| p.0 < t && !p.1.is_nan())
                    .map(|p| p.1),
                Fill::Linear => {
                    let p = (0..k)
                        .rev()
                        .find_map(|j| mean_of(j).map(|v| (start + j * step, v)));
                    let q = (k + 1..n).find_map(|j| mean_of(j).map(|v| (start + j * step, v)));
                    p.zip(q).map(|((bp, vp), (bn, vn))| {
                        vp + (vn - vp) * ((t - bp) as f64 / (bn - bp) as f64)
                    })
                }
            });
            (t, v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_of_only_nan_counts_as_empty() {
        let s = [(0, 4.0), (5, f64::NAN)];
        assert_eq!(
            resample(&s, 0, 10, 5, Fill::Null),
            vec![(0, Some(4.0)), (5, None)]
        );
        assert_eq!(resample(&s, 0, 10, 5, Fill::Zero)[1], (5, Some(0.0)));
    }

    #[test]
    fn linear_needs_a_neighbour_on_both_sides() {
        let s = [(0, 0.0), (20, 8.0)];
        let v: Vec<_> = resample(&s, 0, 30, 5, Fill::Linear)
            .into_iter()
            .map(|p| p.1)
            .collect();
        assert_eq!(
            v,
            vec![Some(0.0), Some(2.0), Some(4.0), Some(6.0), Some(8.0), None]
        );
    }
}
