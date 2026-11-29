//! GROUPING SETS, ROLLUP and CUBE.
//!
//! `ROLLUP(a, b)` is the sets (a, b), (a), (); `CUBE(a, b)` is all four subsets. SUM and COUNT are distributive, so
//! [`grouping_fast`] derives every set from ONE pass grouped by all dimensions. [`grouping_naive`] rescans the table
//! per set. The GROUPING() bitmask tells a rolled-up NULL from a real NULL in the data.

use std::collections::BTreeMap;

use crate::Row;

/// One output row of a grouping query.
pub(crate) type GRow = (Vec<Option<i64>>, u32, i64, i64); // (key with None for rolled-up dims, GROUPING bitmask, SUM(m), COUNT(*))

/// The grouping sets of `ROLLUP(d0, .., d(k-1))`.
pub fn rollup(k: usize) -> Vec<Vec<usize>> {
    (0..=k).rev().map(|len| (0..len).collect()).collect() // ROLLUP(d0,d1,d2) = (d0,d1,d2), (d0,d1), (d0), ()
}
/// The grouping sets of `CUBE(d0, .., d(k-1))`: every subset.
pub(crate) fn cube(k: usize) -> Vec<Vec<usize>> {
    (0..1usize << k)
        .map(|m| (0..k).filter(|i| m >> i & 1 == 1).collect())
        .collect()
}
fn gid(set: &[usize], k: usize) -> u32 {
    (0..k)
        .filter(|i| !set.contains(i))
        .fold(0, |g, i| g | 1 << (k - 1 - i)) // GROUPING(d_i) = 1 when d_i is NOT grouped
}

/// Reference: rescan the whole table once per grouping set.
pub(crate) fn grouping_naive(rows: &[Row], k: usize, m: usize, sets: &[Vec<usize>]) -> Vec<GRow> {
    let mut out = vec![];
    for set in sets {
        let mut g: BTreeMap<Vec<Option<i64>>, (i64, i64)> = BTreeMap::new();
        for r in rows {
            let key: Vec<Option<i64>> = (0..k)
                .map(|i| if set.contains(&i) { r[i] } else { None })
                .collect();
            let e = g.entry(key).or_default();
            e.0 += r[m].unwrap();
            e.1 += 1;
        }
        out.extend(g.into_iter().map(|(key, (s, c))| (key, gid(set, k), s, c)));
    }
    out.sort();
    out
}
/// One pass builds the finest grouping; every other set is derived from it (SUM and COUNT are distributive).
pub fn grouping_fast(rows: &[Row], k: usize, m: usize, sets: &[Vec<usize>]) -> Vec<GRow> {
    let mut finest: BTreeMap<Vec<Option<i64>>, (i64, i64)> = BTreeMap::new();
    for r in rows {
        let e = finest.entry((0..k).map(|i| r[i]).collect()).or_default();
        e.0 += r[m].unwrap();
        e.1 += 1;
    }
    let mut out = vec![];
    for set in sets {
        let mut g: BTreeMap<Vec<Option<i64>>, (i64, i64)> = BTreeMap::new();
        for (key, &(s, c)) in &finest {
            let e = g
                .entry(
                    (0..k)
                        .map(|i| if set.contains(&i) { key[i] } else { None })
                        .collect(),
                )
                .or_default();
            e.0 += s;
            e.1 += c;
        }
        out.extend(g.into_iter().map(|(key, (s, c))| (key, gid(set, k), s, c)));
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollup_and_cube_produce_the_textbook_sets() {
        assert_eq!(rollup(2), vec![vec![0, 1], vec![0], vec![]]);
        assert_eq!(cube(2), vec![vec![], vec![0], vec![1], vec![0, 1]]);
        assert_eq!(gid(&[0], 2), 0b01, "d1 rolled up");
    }

    #[test]
    fn a_real_null_keeps_grouping_bit_zero() {
        let rows: Vec<Row> = vec![
            vec![None, Some(4)],
            vec![Some(1), Some(6)],
            vec![None, Some(1)],
        ];
        let out = grouping_fast(&rows, 1, 1, &rollup(1));
        assert_eq!(out, grouping_naive(&rows, 1, 1, &rollup(1)));
        assert!(
            out.contains(&(vec![None], 0, 5, 2)),
            "the NULL group is data: {out:?}"
        );
        assert!(
            out.contains(&(vec![None], 1, 11, 3)),
            "the grand total is a subtotal NULL"
        );
    }
}
