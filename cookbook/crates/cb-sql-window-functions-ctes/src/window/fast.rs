//! The efficient window operator, the standard algorithm.
//!
//! 1. SORT the row ids by (partition keys, order keys), stably, so ROW_NUMBER is deterministic.
//! 2. Walk the sorted rows in runs of equal partition key.
//! 3. Give each row a frame [lo, hi) of sorted positions: position arithmetic for ROWS, binary search on the order
//!    keys for RANGE.
//! 4. Evaluate: SUM/COUNT/AVG by prefix sums, MIN/MAX by the segment tree, ranks from positions and peer groups.

use crate::Row;
use crate::window::segtree::SegTree;
use crate::window::spec::{
    Bound, DEFAULT_FRAME, Frame, Key, Mode, WFn, WindowSpec, key_of, range_target,
};

/// Frame [lo, hi) of sorted position p in a partition of k rows. Empty frames come back as lo == hi.
fn frame_fast(f: &Frame, p: usize, k: usize, keys: &[Key]) -> (usize, usize) {
    let (lo, hi) = match f.mode {
        Mode::Rows => {
            let (pi, ki) = (p as i64, k as i64);
            let lo = match f.start {
                Bound::UnboundedPreceding => 0,
                Bound::Preceding(m) => pi - m,
                Bound::CurrentRow => pi,
                Bound::Following(m) => pi + m,
                Bound::UnboundedFollowing => ki,
            };
            let hi = match f.end {
                Bound::UnboundedPreceding => 0,
                Bound::Preceding(m) => pi - m + 1,
                Bound::CurrentRow => pi + 1,
                Bound::Following(m) => pi + m + 1,
                Bound::UnboundedFollowing => ki,
            };
            (lo.clamp(0, ki) as usize, hi.clamp(0, ki) as usize)
        }
        Mode::Range => {
            // Binary search on the sorted keys: first position >= start target, one past the last position <= end target.
            let lo = match f.start {
                Bound::UnboundedPreceding => 0,
                Bound::UnboundedFollowing => k,
                b => {
                    let t = range_target(&keys[p], b);
                    keys.partition_point(|x| *x < t)
                }
            };
            let hi = match f.end {
                Bound::UnboundedFollowing => k,
                Bound::UnboundedPreceding => 0,
                b => {
                    let t = range_target(&keys[p], b);
                    keys.partition_point(|x| *x <= t)
                }
            };
            (lo, hi)
        }
    };
    if lo >= hi { (0, 0) } else { (lo, hi) }
}

fn ntile(p: usize, k: usize, n: usize) -> usize {
    // First k % n buckets get one extra row.
    let (q, r) = (k / n, k % n);
    if p < r * (q + 1) {
        p / (q + 1) + 1
    } else {
        r + (p - r * (q + 1)) / q + 1
    }
}

/// Evaluates `f` over `spec` for every row of `rows`, in input order. `None` is NULL.
pub fn window_fast(rows: &[Row], spec: &WindowSpec, f: &WFn) -> Vec<Option<f64>> {
    let n = rows.len();
    let keys: Vec<Key> = rows.iter().map(|r| key_of(r, &spec.order)).collect();
    let pk: Vec<Vec<Option<i64>>> = rows
        .iter()
        .map(|r| spec.part.iter().map(|&c| r[c]).collect())
        .collect();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| pk[a].cmp(&pk[b]).then_with(|| keys[a].cmp(&keys[b]))); // stable: ties keep input order
    let frame = spec.frame.unwrap_or(DEFAULT_FRAME);
    let mut out = vec![None; n];
    let mut s = 0;
    while s < n {
        let mut e = s + 1;
        while e < n && pk[idx[e]] == pk[idx[s]] {
            e += 1;
        }
        let part = &idx[s..e];
        let k = part.len();
        let pkeys: Vec<Key> = part.iter().map(|&i| keys[i].clone()).collect();
        let vals: Vec<Option<i64>> = part
            .iter()
            .map(|&i| f.column().and_then(|c| rows[i][c]))
            .collect();
        // Prefix sums and counts of non-NULL values: SUM/COUNT/AVG of any frame in O(1).
        let (mut ps, mut pc) = (vec![0i64; k + 1], vec![0i64; k + 1]);
        for i in 0..k {
            ps[i + 1] = ps[i] + vals[i].unwrap_or(0);
            pc[i + 1] = pc[i] + vals[i].is_some() as i64;
        }
        let tree = matches!(f, WFn::Min(_) | WFn::Max(_))
            .then(|| SegTree::build(&vals, matches!(f, WFn::Min(_))));
        let (mut first_of_peers, mut dense) = (0usize, 0usize);
        for p in 0..k {
            if p == 0 || pkeys[p] != pkeys[p - 1] {
                first_of_peers = p; // peers = equal order key; both RANK and DENSE_RANK are driven by peer-group starts
                dense += 1;
            }
            let (lo, hi) = if f.uses_frame() {
                frame_fast(&frame, p, k, &pkeys)
            } else {
                (0, 0)
            };
            let sum = ps[hi] - ps[lo];
            let cnt = pc[hi] - pc[lo];
            let r: Option<f64> = match *f {
                WFn::RowNumber => Some((p + 1) as f64),
                WFn::Rank => Some((first_of_peers + 1) as f64),
                WFn::DenseRank => Some(dense as f64),
                WFn::Ntile(m) => Some(ntile(p, k, m) as f64),
                WFn::Lag(_, off, d) => if p >= off { vals[p - off] } else { d }.map(|v| v as f64),
                WFn::Lead(_, off, d) => {
                    if p + off < k { vals[p + off] } else { d }.map(|v| v as f64)
                }
                WFn::FirstValue(_) => (lo < hi).then(|| vals[lo]).flatten().map(|v| v as f64),
                WFn::LastValue(_) => (lo < hi).then(|| vals[hi - 1]).flatten().map(|v| v as f64),
                WFn::Sum(_) => (cnt > 0).then_some(sum as f64),
                WFn::Avg(_) => (cnt > 0).then(|| sum as f64 / cnt as f64),
                WFn::Count(_) => Some(cnt as f64),
                WFn::Min(_) | WFn::Max(_) => tree.as_ref().unwrap().query(lo, hi).map(|v| v as f64),
            };
            out[part[p]] = r;
        }
        s = e;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::spec::OrderKey;

    fn by_col0(frame: Option<Frame>) -> WindowSpec {
        WindowSpec {
            part: vec![],
            order: vec![OrderKey {
                col: 0,
                desc: false,
                nulls_first: false,
            }],
            frame,
        }
    }

    #[test]
    fn the_default_frame_sums_up_to_and_including_the_peers() {
        let rows: Vec<Row> = [1, 2, 2, 3].iter().map(|&v| vec![Some(v)]).collect();
        let sums = window_fast(&rows, &by_col0(None), &WFn::Sum(0));
        assert_eq!(sums, vec![Some(1.0), Some(5.0), Some(5.0), Some(8.0)]);
        let ranks = window_fast(&rows, &by_col0(None), &WFn::Rank);
        assert_eq!(ranks, vec![Some(1.0), Some(2.0), Some(2.0), Some(4.0)]);
    }

    #[test]
    fn a_range_frame_selects_by_value_not_position() {
        let rows: Vec<Row> = [1, 2, 5, 6].iter().map(|&v| vec![Some(v)]).collect();
        let frame = Frame {
            mode: Mode::Range,
            start: Bound::Preceding(1),
            end: Bound::CurrentRow,
        };
        let counts = window_fast(&rows, &by_col0(Some(frame)), &WFn::Count(0));
        assert_eq!(counts, vec![Some(1.0), Some(2.0), Some(1.0), Some(2.0)]);
    }

    #[test]
    fn ntile_spreads_the_remainder_over_the_first_buckets() {
        let buckets: Vec<usize> = (0..7).map(|p| ntile(p, 7, 3)).collect();
        assert_eq!(buckets, vec![1, 1, 1, 2, 2, 3, 3]);
    }
}
