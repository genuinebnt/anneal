//! A segment tree for MIN and MAX over a frame. MAX cannot be "un-added" when a row leaves the frame, so prefix
//! sums do not work for it: this answers any range in O(log n).

// ---- segment tree for MIN / MAX over a frame
pub(crate) struct SegTree {
    n: usize,
    t: Vec<Option<i64>>,
    is_min: bool,
}
impl SegTree {
    fn combine(is_min: bool, a: Option<i64>, b: Option<i64>) -> Option<i64> {
        match (a, b) {
            (None, x) | (x, None) => x, // NULLs are ignored by aggregates
            (Some(x), Some(y)) => Some(if is_min { x.min(y) } else { x.max(y) }),
        }
    }
    pub(crate) fn build(vals: &[Option<i64>], is_min: bool) -> Self {
        let n = vals.len().max(1);
        let mut t = vec![None; 2 * n];
        t[n..n + vals.len()].copy_from_slice(vals);
        for i in (1..n).rev() {
            t[i] = Self::combine(is_min, t[2 * i], t[2 * i + 1]);
        }
        SegTree { n, t, is_min }
    }
    /// Aggregate of positions [lo, hi) in O(log n).
    pub(crate) fn query(&self, lo: usize, hi: usize) -> Option<i64> {
        let (mut l, mut r, mut acc) = (lo + self.n, hi + self.n, None);
        while l < r {
            if l & 1 == 1 {
                acc = Self::combine(self.is_min, acc, self.t[l]);
                l += 1;
            }
            if r & 1 == 1 {
                r -= 1;
                acc = Self::combine(self.is_min, acc, self.t[r]);
            }
            l >>= 1;
            r >>= 1;
        }
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_range_matches_a_scan_and_nulls_are_skipped() {
        let vals = [Some(4), None, Some(-2), Some(9), None, Some(1), Some(7)];
        let (min, max) = (SegTree::build(&vals, true), SegTree::build(&vals, false));
        for lo in 0..vals.len() {
            for hi in lo..=vals.len() {
                let scan = || vals[lo..hi].iter().flatten().copied();
                assert_eq!(min.query(lo, hi), scan().min(), "[{lo}, {hi})");
                assert_eq!(max.query(lo, hi), scan().max(), "[{lo}, {hi})");
            }
        }
    }
}
