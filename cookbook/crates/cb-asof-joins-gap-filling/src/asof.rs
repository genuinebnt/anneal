//! The ASOF join: each left row meets the right row "as of" its time, per key. BACKWARD, FORWARD or NEAREST, with a
//! tolerance, with or without exact matches, and First/Last for a run of equal timestamps.
//!
//! Right rows are grouped per key into runs of equal timestamps. The MERGE join moves per-key pointers forward while the
//! sorted left advances, O(n + m). The BINARY-SEARCH join uses `partition_point`, O(n log m), on a left side in any
//! order. Both feed the same `choose`, and a brute-force oracle checks them.

use std::collections::HashMap;

use crate::events::{DupPolicy, Ev};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dir {
    Backward,
    Forward,
    Nearest,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct AsofCfg {
    pub(crate) dir: Dir,
    pub(crate) tolerance: Option<i64>,
    pub(crate) allow_exact: bool,
    pub(crate) dup: DupPolicy, // only First/Last are meaningful: which row of an equal-timestamp run to return
    pub(crate) skip_nan: bool,
}
/// Rows of one key with equal timestamps collapse to a run remembering the first and last row index.
#[derive(Clone, Copy, Debug)]
struct Run {
    ts: i64,
    first: usize,
    last: usize,
}
fn build_runs(right: &[Ev], skip_nan: bool) -> HashMap<u32, Vec<Run>> {
    let mut m: HashMap<u32, Vec<Run>> = HashMap::new();
    for (i, e) in right.iter().enumerate() {
        if skip_nan && e.val.is_nan() {
            continue;
        }
        let runs = m.entry(e.key).or_default();
        match runs.last_mut() {
            Some(r) if r.ts == e.ts => r.last = i,
            _ => runs.push(Run {
                ts: e.ts,
                first: i,
                last: i,
            }),
        }
    }
    m
}
/// Shared decision once the position is known: `lo` = runs with ts < t, `hi` = runs with ts <= t.
fn choose(runs: &[Run], lo: usize, hi: usize, t: i64, c: &AsofCfg) -> Option<usize> {
    let within = |d: i64| c.tolerance.is_none_or(|tol| d <= tol);
    let back = if c.allow_exact { hi } else { lo }
        .checked_sub(1)
        .map(|i| runs[i])
        .filter(|r| within(t - r.ts));
    let fwd = runs
        .get(if c.allow_exact { lo } else { hi })
        .copied()
        .filter(|r| within(r.ts - t));
    let run = match c.dir {
        Dir::Backward => back,
        Dir::Forward => fwd,
        Dir::Nearest => match (back, fwd) {
            (Some(b), Some(f)) => Some(if t - b.ts <= f.ts - t { b } else { f }),
            (b, f) => b.or(f),
        },
    }?;
    Some(if c.dup == DupPolicy::First {
        run.first
    } else {
        run.last
    })
}
/// O(n + m): `left` must be sorted by ts; per-key pointers only advance.
pub(crate) fn asof_merge(left: &[Ev], right: &[Ev], c: &AsofCfg) -> Vec<Option<usize>> {
    assert!(
        left.windows(2).all(|w| w[0].ts <= w[1].ts),
        "merge join needs a sorted left side"
    );
    let runs = build_runs(right, c.skip_nan);
    let mut ptr: HashMap<u32, (usize, usize)> = HashMap::new();
    left.iter()
        .map(|l| {
            let rs = runs.get(&l.key)?;
            let (lo, hi) = ptr.entry(l.key).or_insert((0, 0));
            while *lo < rs.len() && rs[*lo].ts < l.ts {
                *lo += 1;
            }
            *hi = (*hi).max(*lo);
            while *hi < rs.len() && rs[*hi].ts <= l.ts {
                *hi += 1;
            }
            choose(rs, *lo, *hi, l.ts, c)
        })
        .collect()
}
/// O(n log m): any left order.
pub(crate) fn asof_bsearch(left: &[Ev], right: &[Ev], c: &AsofCfg) -> Vec<Option<usize>> {
    let runs = build_runs(right, c.skip_nan);
    left.iter()
        .map(|l| {
            let rs = runs.get(&l.key)?;
            let lo = rs.partition_point(|r| r.ts < l.ts);
            let hi = rs.partition_point(|r| r.ts <= l.ts);
            choose(rs, lo, hi, l.ts, c)
        })
        .collect()
}
/// Independent brute force straight from the definitions.
pub(crate) fn asof_oracle(left: &[Ev], right: &[Ev], c: &AsofCfg) -> Vec<Option<usize>> {
    left.iter()
        .map(|l| {
            let cands: Vec<usize> = (0..right.len())
                .filter(|&j| {
                    let r = &right[j];
                    let d = r.ts - l.ts; // negative = right is earlier
                    r.key == l.key
                        && !(c.skip_nan && r.val.is_nan())
                        && c.tolerance.is_none_or(|t| d.abs() <= t)
                        && (c.allow_exact || d != 0)
                        && match c.dir {
                            Dir::Backward => d <= 0,
                            Dir::Forward => d >= 0,
                            Dir::Nearest => true,
                        }
                })
                .collect();
            // rank: smallest distance, then earlier side (BACKWARD wins ties), then First/Last by index
            let best_ts = cands
                .iter()
                .map(|&j| ((right[j].ts - l.ts).abs(), right[j].ts > l.ts))
                .min()?;
            let same: Vec<usize> = cands
                .into_iter()
                .filter(|&j| ((right[j].ts - l.ts).abs(), right[j].ts > l.ts) == best_ts)
                .collect();
            Some(if c.dup == DupPolicy::First {
                *same.first().unwrap()
            } else {
                *same.last().unwrap()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: AsofCfg = AsofCfg {
        dir: Dir::Backward,
        tolerance: None,
        allow_exact: true,
        dup: DupPolicy::Last,
        skip_nan: false,
    };

    fn ev(ts: i64, val: f64) -> Ev {
        Ev { ts, key: 0, val }
    }

    #[test]
    fn a_match_past_the_tolerance_is_none_not_the_next_best() {
        let right = [ev(0, 1.0), ev(10, 2.0)];
        let left = [ev(15, 0.0)];
        let cfg = AsofCfg {
            tolerance: Some(4),
            ..BACK
        };
        assert_eq!(asof_merge(&left, &right, &cfg), vec![None]);
        assert_eq!(asof_bsearch(&left, &right, &cfg), vec![None]);
    }

    #[test]
    fn first_and_last_pick_inside_a_run_of_equal_timestamps() {
        let right = [ev(5, 1.0), ev(5, 2.0), ev(5, 3.0)];
        let left = [ev(6, 0.0)];
        let first = AsofCfg {
            dup: DupPolicy::First,
            ..BACK
        };
        assert_eq!(asof_bsearch(&left, &right, &first), vec![Some(0)]);
        assert_eq!(asof_bsearch(&left, &right, &BACK), vec![Some(2)]);
    }

    #[test]
    fn skip_nan_returns_the_last_valid_observation() {
        let right = [ev(1, 1.0), ev(2, f64::NAN)];
        let left = [ev(3, 0.0)];
        assert_eq!(asof_merge(&left, &right, &BACK), vec![Some(1)]);
        let skip = AsofCfg {
            skip_nan: true,
            ..BACK
        };
        assert_eq!(asof_merge(&left, &right, &skip), vec![Some(0)]);
    }

    #[test]
    fn nearest_breaks_a_tie_backward() {
        let right = [ev(8, 1.0), ev(12, 2.0)];
        let left = [ev(10, 0.0)];
        let cfg = AsofCfg {
            dir: Dir::Nearest,
            ..BACK
        };
        assert_eq!(asof_oracle(&left, &right, &cfg), vec![Some(0)]);
        assert_eq!(asof_merge(&left, &right, &cfg), vec![Some(0)]);
    }
}
