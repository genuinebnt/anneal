//! The chosen plan: extracted from the winners, it knows which sort order it delivers and prints itself as EXPLAIN.

use std::fmt::Write as _;

use crate::memo::{Entry, POp};
use crate::query::{GroupId, NCOL, Query, Req, bits, col_id};
use crate::search::Optimizer;

pub(crate) struct Plan {
    pub(crate) op: POp,
    pub(crate) kids: Vec<Plan>,
    rows: f64,
    pub(crate) cost: f64,
}

impl Plan {
    pub(crate) fn tables(&self) -> u32 {
        match self.op {
            POp::Seq { t, .. } | POp::Index { t, .. } => 1 << t,
            _ => self.kids.iter().fold(0, |m, k| m | k.tables()),
        }
    }
    /// does this plan deliver rows sorted by column `col`?
    pub(crate) fn delivers(&self, col: usize) -> bool {
        match self.op {
            POp::Index { t, .. } => col == col_id(t, 0),
            POp::Filter { .. } => self.kids[0].delivers(col),
            POp::Merge { lc, rc } => col == lc || col == rc,
            POp::Sort { col: c } => c == col,
            _ => false,
        }
    }
    pub(crate) fn count(&self, pred: &dyn Fn(&POp) -> bool) -> usize {
        usize::from(pred(&self.op)) + self.kids.iter().map(|k| k.count(pred)).sum::<usize>()
    }
    pub(crate) fn explain(&self, q: &Query, depth: usize, out: &mut String) {
        let fs = |fm: u32| {
            bits(fm)
                .map(|i| {
                    let f = &q.filters[i];
                    format!(" [t{}.c{} in {}..{}]", f.t, f.col, f.lo, f.hi)
                })
                .collect::<String>()
        };
        let name = match self.op {
            POp::Seq { t, fm } => format!("SeqScan t{t}{}", fs(fm)),
            POp::Index { t, fm } => format!("IndexScan t{t}.c0{}", fs(fm)),
            POp::Filter { fm } => format!("Filter{}", fs(fm)),
            POp::Hash => "HashJoin".into(),
            POp::NestedLoop => "NestedLoopJoin".into(),
            POp::Merge { lc, rc } => format!(
                "MergeJoin t{}.c{} = t{}.c{}",
                lc / NCOL,
                lc % NCOL,
                rc / NCOL,
                rc % NCOL
            ),
            POp::Sort { col } => format!("Sort t{}.c{}   <- enforcer", col / NCOL, col % NCOL),
        };
        let _ = writeln!(
            out,
            "{}{:<46} rows={:<9.1} cost={:.1}",
            "  ".repeat(depth),
            name,
            self.rows,
            self.cost
        );
        for k in &self.kids {
            k.explain(q, depth + 1, out);
        }
    }
}
impl Optimizer<'_> {
    // ----- plan extraction

    pub(crate) fn extract(&self, g: GroupId, req: Req) -> Plan {
        let Some(Entry::Won(w)) = self.memo.winners.get(&(g, req)) else {
            panic!("no winner for G{g} {req:?}")
        };
        Plan {
            op: w.pe.op,
            kids: w
                .pe
                .kids
                .iter()
                .map(|&(cg, cr)| self.extract(cg, cr))
                .collect(),
            rows: self.memo.groups[g].card,
            cost: w.cost,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::col_id;

    fn leaf(op: POp) -> Plan {
        Plan {
            op,
            kids: vec![],
            rows: 1.0,
            cost: 1.0,
        }
    }

    #[test]
    fn a_filter_keeps_its_input_order_and_a_hash_join_has_none() {
        let f = Plan {
            op: POp::Filter { fm: 1 },
            kids: vec![leaf(POp::Index { t: 2, fm: 0 })],
            rows: 1.0,
            cost: 2.0,
        };
        assert!(f.delivers(col_id(2, 0)) && !f.delivers(col_id(2, 1)));
        let h = Plan {
            op: POp::Hash,
            kids: vec![f, leaf(POp::Seq { t: 0, fm: 0 })],
            rows: 1.0,
            cost: 3.0,
        };
        assert!(!h.delivers(col_id(2, 0)));
        assert_eq!(h.tables(), 0b101);
        assert_eq!(
            h.count(&|o| matches!(o, POp::Index { .. } | POp::Seq { .. })),
            2
        );
    }
}
