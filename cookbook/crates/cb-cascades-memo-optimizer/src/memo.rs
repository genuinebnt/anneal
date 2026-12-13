//! The memo: groups of logically equivalent expressions whose inputs are GROUPS, not trees. Inserting an expression
//! that already exists returns its group (duplicate detection), so the rules cannot loop forever.

use std::collections::HashMap;

use crate::query::{GroupId, Query, Req};

/// LOGICAL group expression: inputs are groups. Derived Hash/Eq is the duplicate-detection fingerprint.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum LOp {
    Get(usize),
    Select(u32, GroupId), // filter mask, input
    Join(GroupId, GroupId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum POp {
    Seq { t: usize, fm: u32 },
    Index { t: usize, fm: u32 },
    Filter { fm: u32 },
    Hash,
    NestedLoop,
    Merge { lc: usize, rc: usize },
    Sort { col: usize },
}

/// PHYSICAL group expression with the property each input is REQUIRED to deliver
#[derive(Clone, Debug)]
pub(crate) struct PExpr {
    pub(crate) op: POp,
    pub(crate) kids: Vec<(GroupId, Req)>,
}

pub(crate) struct Group {
    pub(crate) key: (u32, u32), // (tables, applied filters) = the group's identity and schema
    pub(crate) card: f64,       // logical property
    pub(crate) exprs: Vec<LOp>,
    pub(crate) explored: bool,
}

#[derive(Clone)]
pub(crate) struct Winner {
    pub(crate) cost: f64,
    pub(crate) pe: PExpr,
}
pub(crate) enum Entry {
    Won(Winner),
    Failed(f64), // no plan with cost <= limit exists
}

pub(crate) struct Memo<'a> {
    pub(crate) q: &'a Query,
    pub(crate) groups: Vec<Group>,
    pub(crate) by_key: HashMap<(u32, u32), GroupId>,
    pub(crate) by_expr: HashMap<LOp, (GroupId, usize)>,
    pub(crate) winners: HashMap<(GroupId, Req), Entry>,
}

impl<'a> Memo<'a> {
    pub(crate) fn tables(&self, g: GroupId) -> u32 {
        self.groups[g].key.0
    }
    fn key_of(&self, op: &LOp) -> (u32, u32) {
        match *op {
            LOp::Get(t) => (1 << t, 0),
            LOp::Select(m, c) => (self.groups[c].key.0, self.groups[c].key.1 | m),
            LOp::Join(l, r) => (
                self.groups[l].key.0 | self.groups[r].key.0,
                self.groups[l].key.1 | self.groups[r].key.1,
            ),
        }
    }
    /// insert an expression: an existing fingerprint returns (its group, None); otherwise it joins the group with the same logical identity
    /// (created on demand) and returns its index there.
    pub(crate) fn insert(&mut self, op: LOp) -> (GroupId, Option<usize>) {
        if let Some(&(g, _)) = self.by_expr.get(&op) {
            return (g, None);
        }
        let key = self.key_of(&op);
        let g = match self.by_key.get(&key) {
            Some(&g) => g,
            None => {
                self.groups.push(Group {
                    key,
                    card: self.q.card(key.0, key.1),
                    exprs: vec![],
                    explored: false,
                });
                self.by_key.insert(key, self.groups.len() - 1);
                self.groups.len() - 1
            }
        };
        self.groups[g].exprs.push(op);
        let idx = self.groups[g].exprs.len() - 1;
        self.by_expr.insert(op, (g, idx));
        (g, Some(idx))
    }
    pub(crate) fn lop_text(&self, op: &LOp) -> String {
        match op {
            LOp::Get(t) => format!("Get(t{t})"),
            LOp::Select(m, c) => format!("Select({m:#b},G{c})"),
            LOp::Join(l, r) => format!("Join(G{l},G{r})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Query;
    use crate::search::Optimizer;

    #[test]
    fn a_duplicate_expression_is_found_and_a_commuted_one_joins_the_same_group() {
        let q = Query::shaped(2, true, 100.0);
        let mut o = Optimizer::new(&q, true);
        let m = &mut o.memo;
        let (a, b) = (m.insert(LOp::Get(0)).0, m.insert(LOp::Get(1)).0);
        let (g, new) = m.insert(LOp::Join(a, b));
        assert_eq!(new, None, "the initial plan already holds Join(t0, t1)");
        let (g2, new2) = m.insert(LOp::Join(b, a));
        assert_eq!(g2, g, "same tables, same filters: the same group");
        assert!(new2.is_some());
        assert_eq!(m.lop_text(&LOp::Join(b, a)), format!("Join(G{b},G{a})"));
    }
}
