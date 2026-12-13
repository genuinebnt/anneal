//! The WINDOW join (every right row within [t - a, t + b] of a left row, by sliding pointers) and the INTERVAL join
//! (pairs of half-open intervals that overlap, by a sweep over interval starts with an active set per side). Each has
//! an O(n * m) oracle.

use std::collections::HashMap;

use crate::events::Ev;

/// For each left row, indices of right rows (same key) with t-a <= ts <= t+b, in right order. Left sorted.
pub(crate) fn window_join(left: &[Ev], right: &[Ev], a: i64, b: i64) -> Vec<Vec<usize>> {
    let mut by_key: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, r) in right.iter().enumerate() {
        by_key.entry(r.key).or_default().push(i);
    }
    let mut ptr: HashMap<u32, (usize, usize)> = HashMap::new();
    left.iter()
        .map(|l| {
            let Some(idx) = by_key.get(&l.key) else {
                return vec![];
            };
            let (lo, hi) = ptr.entry(l.key).or_insert((0, 0));
            while *lo < idx.len() && right[idx[*lo]].ts < l.ts - a {
                *lo += 1;
            }
            *hi = (*hi).max(*lo);
            while *hi < idx.len() && right[idx[*hi]].ts <= l.ts + b {
                *hi += 1;
            }
            idx[*lo..*hi].to_vec()
        })
        .collect()
}
pub(crate) fn window_oracle(left: &[Ev], right: &[Ev], a: i64, b: i64) -> Vec<Vec<usize>> {
    left.iter()
        .map(|l| {
            (0..right.len())
                .filter(|&j| {
                    right[j].key == l.key && right[j].ts >= l.ts - a && right[j].ts <= l.ts + b
                })
                .collect()
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Iv {
    pub(crate) key: u32,
    pub(crate) start: i64,
    pub(crate) end: i64, // half-open [start, end)
}
/// All (left, right) index pairs with the same key whose half-open intervals overlap. Sweep by start; active sets drop expired intervals.
pub(crate) fn interval_join(left: &[Iv], right: &[Iv]) -> Vec<(usize, usize)> {
    #[derive(Clone, Copy)]
    struct Item {
        side: u8,
        idx: usize,
        iv: Iv,
    }
    let mut items: Vec<Item> = left
        .iter()
        .enumerate()
        .map(|(i, &iv)| Item {
            side: 0,
            idx: i,
            iv,
        })
        .collect();
    items.extend(right.iter().enumerate().map(|(i, &iv)| Item {
        side: 1,
        idx: i,
        iv,
    }));
    items.retain(|it| it.iv.start < it.iv.end); // empty intervals overlap nothing
    items.sort_by_key(|it| (it.iv.start, it.side, it.idx));
    let mut active: [HashMap<u32, Vec<Item>>; 2] = [HashMap::new(), HashMap::new()];
    let mut out = vec![];
    for it in items {
        let other = &mut active[1 - it.side as usize];
        if let Some(list) = other.get_mut(&it.iv.key) {
            list.retain(|o| o.iv.end > it.iv.start);
            for o in list.iter() {
                out.push(if it.side == 0 {
                    (it.idx, o.idx)
                } else {
                    (o.idx, it.idx)
                });
            }
        }
        active[it.side as usize]
            .entry(it.iv.key)
            .or_default()
            .push(it);
    }
    out.sort();
    out
}
pub(crate) fn interval_oracle(left: &[Iv], right: &[Iv]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (i, l) in left.iter().enumerate() {
        for (j, r) in right.iter().enumerate() {
            if l.key == r.key
                && l.start < r.end
                && r.start < l.end
                && l.start < l.end
                && r.start < r.end
            {
                out.push((i, j));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iv(start: i64, end: i64) -> Iv {
        Iv { key: 0, start, end }
    }

    #[test]
    fn half_open_intervals_that_touch_do_not_overlap() {
        assert_eq!(interval_join(&[iv(0, 5)], &[iv(5, 9)]), vec![]);
        assert_eq!(interval_join(&[iv(0, 5)], &[iv(4, 9)]), vec![(0, 0)]);
    }

    #[test]
    fn an_empty_interval_overlaps_nothing() {
        assert_eq!(interval_join(&[iv(3, 3)], &[iv(0, 9)]), vec![]);
    }

    #[test]
    fn the_window_includes_both_ends() {
        let ev = |ts| Ev {
            ts,
            key: 0,
            val: 0.0,
        };
        let right = [ev(7), ev(8), ev(12), ev(13)];
        assert_eq!(window_join(&[ev(10)], &right, 2, 2), vec![vec![1, 2]]);
    }
}
