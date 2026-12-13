//! Random inputs for the window check: small tables with many NULLs and ties, random window specs (ROWS and RANGE
//! frames with offsets), and the 14 functions every spec is evaluated with.

use crate::Row;
use crate::checks::Rng;
use crate::window::spec::{Bound, Frame, Mode, OrderKey, WFn, WindowSpec};

pub(crate) fn random_table(rng: &mut Rng, n: usize) -> Vec<Row> {
    // columns: 0 = partition key, 1 = order key, 2 = second order key, 3 = value; ~15% NULLs, tiny domains to force ties.
    let mut cell = |dom: u64| {
        if rng.below(100) < 15 {
            None
        } else {
            Some(rng.below(dom) as i64 - 2)
        }
    };
    (0..n)
        .map(|_| vec![cell(3), cell(6), cell(3), cell(20)])
        .collect()
}

pub(crate) fn random_spec(rng: &mut Rng) -> WindowSpec {
    let part = if rng.below(3) == 0 { vec![] } else { vec![0] };
    let mk = |rng: &mut Rng, col| OrderKey {
        col,
        desc: rng.below(2) == 0,
        nulls_first: rng.below(2) == 0,
    };
    let order = match rng.below(4) {
        0 => vec![],
        1 | 2 => vec![mk(rng, 1)],
        _ => vec![mk(rng, 1), mk(rng, 2)],
    };
    let frame = if rng.below(3) == 0 {
        None
    } else {
        let range = rng.below(2) == 0 && !order.is_empty();
        let off = |rng: &mut Rng| rng.below(4) as i64;
        let (start, end) = if range && order.len() > 1 {
            // multi-column RANGE only allows UNBOUNDED / CURRENT ROW bounds
            (
                if rng.below(2) == 0 {
                    Bound::UnboundedPreceding
                } else {
                    Bound::CurrentRow
                },
                if rng.below(2) == 0 {
                    Bound::CurrentRow
                } else {
                    Bound::UnboundedFollowing
                },
            )
        } else {
            (
                [
                    Bound::UnboundedPreceding,
                    Bound::Preceding(off(rng)),
                    Bound::CurrentRow,
                    Bound::Following(off(rng)),
                ][rng.below(4) as usize],
                [
                    Bound::Preceding(off(rng)),
                    Bound::CurrentRow,
                    Bound::Following(off(rng)),
                    Bound::UnboundedFollowing,
                ][rng.below(4) as usize],
            )
        };
        Some(Frame {
            mode: if range { Mode::Range } else { Mode::Rows },
            start,
            end,
        })
    };
    WindowSpec { part, order, frame }
}

pub(crate) const ALL_FNS: [WFn; 14] = [
    WFn::RowNumber,
    WFn::Rank,
    WFn::DenseRank,
    WFn::Ntile(3),
    WFn::Lag(3, 1, None),
    WFn::Lead(3, 2, Some(-1)),
    WFn::FirstValue(3),
    WFn::LastValue(3),
    WFn::Sum(3),
    WFn::Avg(3),
    WFn::Min(3),
    WFn::Max(3),
    WFn::Count(3),
    WFn::Ntile(1),
];
