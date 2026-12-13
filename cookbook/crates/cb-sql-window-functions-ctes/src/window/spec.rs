//! What a window is: `PARTITION BY`, `ORDER BY` keys (ASC/DESC, NULLS FIRST/LAST), a frame `ROWS|RANGE BETWEEN
//! <start> AND <end>`, and the 14 window functions.
//!
//! [`key_of`] turns a row's ORDER BY values into one comparable key (direction and NULL placement folded in), and
//! [`range_target`] moves a key by a RANGE offset. The default frame with ORDER BY is RANGE UNBOUNDED PRECEDING to
//! CURRENT ROW: the reason LAST_VALUE surprises people.

use crate::Row;

/// One ORDER BY key: a column, its direction and where NULLs go.
#[derive(Clone, Copy, Debug)]
pub struct OrderKey {
    pub col: usize,
    pub desc: bool,
    pub nulls_first: bool,
}
/// One end of a frame. Offsets count rows (ROWS) or order-key values (RANGE).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    UnboundedPreceding,
    Preceding(i64),
    CurrentRow,
    Following(i64),
    UnboundedFollowing,
}
/// ROWS frames count positions; RANGE frames compare ORDER BY values, so peers come in or go out together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Rows,
    Range,
}
/// `ROWS|RANGE BETWEEN start AND end`.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub mode: Mode,
    pub start: Bound,
    pub end: Bound,
}
/// SQL default when no frame is written: RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW (= the whole partition if there is no ORDER BY).
pub(crate) const DEFAULT_FRAME: Frame = Frame {
    mode: Mode::Range,
    start: Bound::UnboundedPreceding,
    end: Bound::CurrentRow,
};

/// `OVER (PARTITION BY part ORDER BY order frame)`, by column index; no frame means [`DEFAULT_FRAME`].
#[derive(Clone, Debug)]
pub struct WindowSpec {
    pub part: Vec<usize>,
    pub order: Vec<OrderKey>,
    pub frame: Option<Frame>,
}
/// The 14 window functions; the `usize` is the column they read.
#[derive(Clone, Copy, Debug)]
pub enum WFn {
    RowNumber,
    Rank,
    DenseRank,
    Ntile(usize),
    Lag(usize, usize, Option<i64>), // column, offset, default
    Lead(usize, usize, Option<i64>),
    FirstValue(usize),
    LastValue(usize),
    Sum(usize),
    Avg(usize),
    Min(usize),
    Max(usize),
    Count(usize),
}
impl WFn {
    pub(crate) fn column(&self) -> Option<usize> {
        match *self {
            WFn::RowNumber | WFn::Rank | WFn::DenseRank | WFn::Ntile(_) => None,
            WFn::Lag(c, ..)
            | WFn::Lead(c, ..)
            | WFn::FirstValue(c)
            | WFn::LastValue(c)
            | WFn::Sum(c)
            | WFn::Avg(c)
            | WFn::Min(c)
            | WFn::Max(c)
            | WFn::Count(c) => Some(c),
        }
    }
    pub(crate) fn uses_frame(&self) -> bool {
        matches!(
            self,
            WFn::FirstValue(_)
                | WFn::LastValue(_)
                | WFn::Sum(_)
                | WFn::Avg(_)
                | WFn::Min(_)
                | WFn::Max(_)
                | WFn::Count(_)
        )
    }
}

/// Sort key of one row: per ORDER BY column (rank, value); rank 0/2 puts NULLs first/last, 1 = a real value (negated for DESC),
/// so ONE lexicographic comparison implements ASC/DESC and NULLS FIRST/LAST for every column.
pub(crate) type Key = Vec<(u8, i64)>;
pub(crate) fn key_of(row: &Row, order: &[OrderKey]) -> Key {
    order
        .iter()
        .map(|k| match row[k.col] {
            None => (if k.nulls_first { 0 } else { 2 }, 0),
            Some(v) => (1, if k.desc { -v } else { v }),
        })
        .collect()
}
/// Key that a RANGE offset bound points at: current key +- n for a value row; a NULL row points at itself (its peers).
pub(crate) fn range_target(key: &Key, b: Bound) -> Key {
    let shift = |d: i64| {
        if key[0].0 == 1 {
            vec![(1, key[0].1 + d)]
        } else {
            key.clone()
        }
    };
    match b {
        Bound::Preceding(n) => shift(-n),
        Bound::Following(n) => shift(n),
        _ => key.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_key_comparison_handles_direction_and_null_placement() {
        let desc_nulls_first = [OrderKey {
            col: 0,
            desc: true,
            nulls_first: true,
        }];
        let mut rows: Vec<Row> = vec![vec![Some(1)], vec![None], vec![Some(5)], vec![Some(3)]];
        rows.sort_by_key(|r| key_of(r, &desc_nulls_first));
        assert_eq!(
            rows,
            vec![vec![None], vec![Some(5)], vec![Some(3)], vec![Some(1)]]
        );
    }

    #[test]
    fn a_range_offset_moves_a_value_key_but_not_a_null_key() {
        let asc = [OrderKey {
            col: 0,
            desc: false,
            nulls_first: false,
        }];
        let k = key_of(&vec![Some(10)], &asc);
        assert_eq!(range_target(&k, Bound::Preceding(3)), vec![(1, 7)]);
        assert_eq!(range_target(&k, Bound::Following(2)), vec![(1, 12)]);
        let null = key_of(&vec![None], &asc);
        assert_eq!(
            range_target(&null, Bound::Preceding(3)),
            null,
            "a NULL row's peers are the other NULLs"
        );
    }
}
