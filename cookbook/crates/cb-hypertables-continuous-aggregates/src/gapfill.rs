//! `time_bucket_gapfill` over sparse bucket values: NULL, zero, LOCF (which may carry a value from before the window)
//! and linear interpolation between neighbours on both sides, with an O(n * m) oracle.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fill {
    Null,
    Zero,
    Locf,
    Linear,
}
fn lerp(vp: f64, vn: f64, bp: i64, bn: i64, b: i64) -> f64 {
    vp + (vn - vp) * ((b - bp) as f64 / (bn - bp) as f64)
}
/// `sparse` = (bucket, value) sorted by bucket with unique buckets and may include buckets outside [start, end) (the neighbours
/// that LOCF and interpolation need). Output one entry per bucket start in [start, end).
pub(crate) fn gapfill(
    sparse: &[(i64, f64)],
    start: i64,
    end: i64,
    w: i64,
    fill: Fill,
) -> Vec<(i64, Option<f64>)> {
    let mut out = vec![];
    let mut b = start;
    while b < end {
        let i = sparse.partition_point(|&(t, _)| t < b); // first >= b
        let v = if i < sparse.len() && sparse[i].0 == b {
            Some(sparse[i].1)
        } else {
            let prev = i.checked_sub(1).map(|j| sparse[j]);
            let next = sparse.get(i).copied();
            match fill {
                Fill::Null => None,
                Fill::Zero => Some(0.0),
                Fill::Locf => prev.map(|p| p.1),
                Fill::Linear => prev.zip(next).map(|(p, n)| lerp(p.1, n.1, p.0, n.0, b)),
            }
        };
        out.push((b, v));
        b += w;
    }
    out
}
pub(crate) fn gapfill_oracle(
    sparse: &[(i64, f64)],
    start: i64,
    end: i64,
    w: i64,
    fill: Fill,
) -> Vec<(i64, Option<f64>)> {
    (0..)
        .map(|k| start + k * w)
        .take_while(|&b| b < end)
        .map(|b| {
            let exact = sparse.iter().find(|p| p.0 == b).map(|p| p.1);
            let prev = sparse.iter().rfind(|p| p.0 < b);
            let next = sparse.iter().find(|p| p.0 > b);
            let v = exact.or(match fill {
                Fill::Null => None,
                Fill::Zero => Some(0.0),
                Fill::Locf => prev.map(|p| p.1),
                Fill::Linear => match (prev, next) {
                    (Some(p), Some(n)) => Some(lerp(p.1, n.1, p.0, n.0, b)),
                    _ => None,
                },
            });
            (b, v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_window_gives_no_buckets_and_no_data_gives_nothing_to_carry() {
        assert_eq!(gapfill(&[(0, 1.0)], 10, 10, 5, Fill::Locf), vec![]);
        assert_eq!(
            gapfill(&[], 0, 10, 5, Fill::Locf),
            vec![(0, None), (5, None)]
        );
    }

    #[test]
    fn linear_uses_neighbours_outside_the_window() {
        let sparse = [(-10, 0.0), (30, 8.0)];
        assert_eq!(
            gapfill(&sparse, 0, 20, 10, Fill::Linear),
            vec![(0, Some(2.0)), (10, Some(4.0))]
        );
    }
}
