//! Bitmap indexes over a small table. Equality-encoded: one bitmap per value. Range-encoded: bitmap v holds the rows
//! with value <= v, so any range is at most two bitmaps. `Q` is a boolean query over columns, answered on the bitmaps
//! or, for the checks, row by row.

use crate::wah::Wah;

pub(crate) struct Table {
    pub(crate) cols: Vec<Vec<u32>>,
    pub(crate) card: Vec<u32>,
}
pub(crate) struct EqIndex {
    pub(crate) maps: Vec<Wah>,
}
pub(crate) struct RangeIndex {
    cum: Vec<Wah>, // cum[v] = rows with value <= v
}
impl EqIndex {
    pub(crate) fn build(col: &[u32], card: u32) -> EqIndex {
        let mut lists: Vec<Vec<u32>> = vec![vec![]; card as usize];
        col.iter()
            .enumerate()
            .for_each(|(i, &v)| lists[v as usize].push(i as u32));
        EqIndex {
            maps: lists
                .into_iter()
                .map(|l| Wah::from_positions(l.into_iter(), col.len()))
                .collect(),
        }
    }
    pub(crate) fn bytes(&self) -> usize {
        self.maps.iter().map(Wah::bytes).sum()
    }
    /// A range as the OR of every value's bitmap (k bitmaps for k values).
    pub(crate) fn range(&self, lo: u32, hi: u32) -> Wah {
        (lo..=hi).map(|v| &self.maps[v as usize]).fold(
            Wah {
                words: vec![],
                nbits: 0,
            },
            |acc, m| {
                if acc.nbits == 0 { m.clone() } else { acc.or(m) }
            },
        )
    }
}
impl RangeIndex {
    pub(crate) fn build(eq: &EqIndex) -> RangeIndex {
        let mut cum: Vec<Wah> = Vec::with_capacity(eq.maps.len());
        for m in &eq.maps {
            cum.push(match cum.last() {
                Some(prev) => prev.or(m),
                None => m.clone(),
            });
        }
        RangeIndex { cum }
    }
    pub(crate) fn bytes(&self) -> usize {
        self.cum.iter().map(Wah::bytes).sum()
    }
    /// At most two bitmap reads and one AND-NOT, independent of the width of the range.
    pub(crate) fn range(&self, lo: u32, hi: u32) -> Wah {
        let upper = &self.cum[hi as usize];
        if lo == 0 {
            upper.clone()
        } else {
            upper.and_not(&self.cum[lo as usize - 1])
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Q {
    Eq(usize, u32),
    Range(usize, u32, u32),
    And(Box<Q>, Box<Q>),
    Or(Box<Q>, Box<Q>),
    Not(Box<Q>),
}
pub(crate) struct Indexes {
    pub(crate) eq: Vec<EqIndex>,
    pub(crate) range: Vec<RangeIndex>,
}
impl Indexes {
    pub(crate) fn eval(&self, q: &Q) -> Wah {
        match q {
            Q::Eq(c, v) => self.eq[*c].maps[*v as usize].clone(),
            Q::Range(c, lo, hi) => self.range[*c].range(*lo, *hi),
            Q::And(a, b) => self.eval(a).and(&self.eval(b)),
            Q::Or(a, b) => self.eval(a).or(&self.eval(b)),
            Q::Not(a) => self.eval(a).not(),
        }
    }
}
pub(crate) fn eval_row(q: &Q, t: &Table, row: usize) -> bool {
    match q {
        Q::Eq(c, v) => t.cols[*c][row] == *v,
        Q::Range(c, lo, hi) => (*lo..=*hi).contains(&t.cols[*c][row]),
        Q::And(a, b) => eval_row(a, t, row) && eval_row(b, t, row),
        Q::Or(a, b) => eval_row(a, t, row) || eval_row(b, t, row),
        Q::Not(a) => !eval_row(a, t, row),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_on_either_encoding_gives_the_same_bitmap() {
        let col: Vec<u32> = (0..1000).map(|i| (i * 7 % 10) as u32).collect();
        let eq = EqIndex::build(&col, 10);
        let range = RangeIndex::build(&eq);
        for (lo, hi) in [(0, 0), (0, 9), (3, 6), (9, 9)] {
            assert_eq!(eq.range(lo, hi), range.range(lo, hi), "{lo}..={hi}");
        }
        let want: Vec<u32> = (0..1000)
            .filter(|&i| (3..=6).contains(&col[i as usize]))
            .collect();
        assert_eq!(range.range(3, 6).positions(), want);
    }

    #[test]
    fn a_query_tree_on_bitmaps_matches_a_row_scan() {
        let t = Table {
            cols: vec![
                (0..500).map(|i| i % 4).collect(),
                (0..500).map(|i| i / 100).collect(),
            ],
            card: vec![4, 5],
        };
        let eq: Vec<EqIndex> = (0..2)
            .map(|c| EqIndex::build(&t.cols[c], t.card[c]))
            .collect();
        let range = eq.iter().map(RangeIndex::build).collect();
        let ix = Indexes { eq, range };
        let q = Q::Or(
            Box::new(Q::Eq(0, 1)),
            Box::new(Q::Not(Box::new(Q::Range(1, 1, 3)))),
        );
        let want: Vec<u32> = (0..500)
            .filter(|&r| eval_row(&q, &t, r))
            .map(|r| r as u32)
            .collect();
        assert_eq!(ix.eval(&q).positions(), want);
    }
}
