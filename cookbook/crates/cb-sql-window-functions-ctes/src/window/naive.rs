//! The reference: every frame re-derived from the definition by scanning the whole partition. Slow (O(n * frame) or
//! worse) and obviously right, so the fast operator is checked against it.

use std::collections::HashSet;

use crate::Row;
use crate::window::spec::{Bound, DEFAULT_FRAME, Mode, WFn, WindowSpec, key_of, range_target};

/// Naive reference: per row, collect its partition, sort it with a key-only comparator, derive the frame by testing EVERY member
/// against the definition of the bounds, then fold. Quadratic or worse; written to be obviously right, not fast.
pub fn window_naive(rows: &[Row], spec: &WindowSpec, f: &WFn) -> Vec<Option<f64>> {
    let frame = spec.frame.unwrap_or(DEFAULT_FRAME);
    let mut out = vec![None; rows.len()];
    for (i, row) in rows.iter().enumerate() {
        let mut members: Vec<usize> = (0..rows.len())
            .filter(|&j| spec.part.iter().all(|&c| rows[j][c] == row[c]))
            .collect();
        members.sort_by_key(|&j| (key_of(&rows[j], &spec.order), j)); // (key, input index) == stable sort
        let k = members.len();
        let p = members.iter().position(|&j| j == i).unwrap();
        let key = |q: usize| key_of(&rows[members[q]], &spec.order);
        let val = |q: usize| f.column().and_then(|c| rows[members[q]][c]);
        // Membership of position q in the frame of position p, straight from the definition of each bound.
        let in_frame = |q: usize| -> bool {
            let (qi, pi) = (q as i64, p as i64);
            let (s_ok, e_ok) = match frame.mode {
                Mode::Rows => (
                    match frame.start {
                        Bound::UnboundedPreceding => true,
                        Bound::Preceding(m) => qi >= pi - m,
                        Bound::CurrentRow => qi >= pi,
                        Bound::Following(m) => qi >= pi + m,
                        Bound::UnboundedFollowing => false,
                    },
                    match frame.end {
                        Bound::UnboundedPreceding => false,
                        Bound::Preceding(m) => qi <= pi - m,
                        Bound::CurrentRow => qi <= pi,
                        Bound::Following(m) => qi <= pi + m,
                        Bound::UnboundedFollowing => true,
                    },
                ),
                Mode::Range => (
                    match frame.start {
                        Bound::UnboundedPreceding => true,
                        Bound::UnboundedFollowing => false,
                        b => key(q) >= range_target(&key(p), b),
                    },
                    match frame.end {
                        Bound::UnboundedFollowing => true,
                        Bound::UnboundedPreceding => false,
                        b => key(q) <= range_target(&key(p), b),
                    },
                ),
            };
            s_ok && e_ok
        };
        let fr: Vec<usize> = if f.uses_frame() {
            (0..k).filter(|&q| in_frame(q)).collect()
        } else {
            vec![]
        };
        let nn: Vec<i64> = fr.iter().filter_map(|&q| val(q)).collect();
        out[i] = match *f {
            WFn::RowNumber => Some((p + 1) as f64),
            WFn::Rank => Some((1 + (0..k).filter(|&q| key(q) < key(p)).count()) as f64),
            WFn::DenseRank => Some(
                (0..k)
                    .map(key)
                    .filter(|kq| *kq <= key(p))
                    .collect::<HashSet<_>>()
                    .len() as f64,
            ),
            WFn::Ntile(m) => Some(
                (0..m)
                    .find(|&b| {
                        p < (0..=b)
                            .map(|x| k / m + usize::from(x < k % m))
                            .sum::<usize>()
                    })
                    .unwrap() as f64
                    + 1.0,
            ),
            WFn::Lag(_, off, d) => if p >= off { val(p - off) } else { d }.map(|v| v as f64),
            WFn::Lead(_, off, d) => if p + off < k { val(p + off) } else { d }.map(|v| v as f64),
            WFn::FirstValue(_) => fr.first().and_then(|&q| val(q)).map(|v| v as f64),
            WFn::LastValue(_) => fr.last().and_then(|&q| val(q)).map(|v| v as f64),
            WFn::Sum(_) => (!nn.is_empty()).then(|| nn.iter().sum::<i64>() as f64),
            WFn::Avg(_) => {
                (!nn.is_empty()).then(|| nn.iter().sum::<i64>() as f64 / nn.len() as f64)
            }
            WFn::Count(_) => Some(nn.len() as f64),
            WFn::Min(_) => nn.iter().min().map(|&v| v as f64),
            WFn::Max(_) => nn.iter().max().map(|&v| v as f64),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::spec::OrderKey;

    #[test]
    fn lag_and_lead_use_their_default_past_the_partition_edge() {
        let rows: Vec<Row> = [(1, 10), (1, 20), (2, 30)]
            .iter()
            .map(|&(p, v)| vec![Some(p), Some(v)])
            .collect();
        let spec = WindowSpec {
            part: vec![0],
            order: vec![OrderKey {
                col: 1,
                desc: false,
                nulls_first: false,
            }],
            frame: None,
        };
        let lag = window_naive(&rows, &spec, &WFn::Lag(1, 1, Some(-1)));
        assert_eq!(lag, vec![Some(-1.0), Some(10.0), Some(-1.0)]);
        let lead = window_naive(&rows, &spec, &WFn::Lead(1, 1, None));
        assert_eq!(lead, vec![Some(20.0), None, None]);
    }
}
