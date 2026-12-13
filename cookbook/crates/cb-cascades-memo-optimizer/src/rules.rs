//! The rules. Transformation rules (commute, associate, push a selection through a join, merge selections) add
//! logical expressions to the memo; implementation rules turn a logical expression into costed physical candidates.
//! Each rule has a pattern and a PROMISE, so the likeliest-useful rules fire first.

use crate::cost;
use crate::memo::{LOp, PExpr, POp};
use crate::query::{GroupId, Req, col_id};
use crate::search::{Optimizer, Task};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Rule {
    Commute,
    Assoc,
    Push,
    Merge,
}
pub(crate) const RULES: [Rule; 4] = [Rule::Assoc, Rule::Commute, Rule::Merge, Rule::Push]; // ascending promise

impl Rule {
    /// PROMISE: higher fires first. Pushdown shrinks inputs (cheap plans early), commutativity is cheap, associativity explodes the memo.
    // `RULES` is written in this order, so the search never calls it: the unit test checks the two agree.
    #[allow(dead_code)]
    fn promise(self) -> u32 {
        match self {
            Rule::Push => 4,
            Rule::Merge => 3,
            Rule::Commute => 2,
            Rule::Assoc => 1,
        }
    }
    /// top-level pattern: the operator the rule is rooted at (input patterns are bound while applying)
    pub(crate) fn matches(self, op: &LOp) -> bool {
        matches!(
            (self, op),
            (Rule::Commute | Rule::Assoc, LOp::Join(..))
                | (Rule::Push | Rule::Merge, LOp::Select(..))
        )
    }
}
impl Optimizer<'_> {
    /// IMPLEMENTATION RULES: logical expression -> physical candidates (promise, expression, local cost) delivering `req` natively
    pub(crate) fn implementations(&self, g: GroupId, req: Req) -> Vec<(u32, PExpr, f64)> {
        let m = &self.memo;
        let q = m.q;
        let mut out = vec![];
        let none = |op, kids| PExpr { op, kids };
        for op in &m.groups[g].exprs {
            match *op {
                LOp::Get(t) => self.scan_candidates(t, 0, req, &mut out),
                LOp::Select(fm, c) => {
                    // pattern Select(Get): bind the input group's expressions; fuse the filter into the scan
                    for inner in &m.groups[c].exprs {
                        if let LOp::Get(t) = *inner {
                            self.scan_candidates(t, fm, req, &mut out);
                        }
                    }
                    // general case: a Filter operator; the order requirement passes straight through to its input
                    let local = cost::filter(m.groups[c].card);
                    out.push((2, none(POp::Filter { fm }, vec![(c, req)]), local));
                }
                LOp::Join(l, r) => {
                    let edges = q.edges_between(m.tables(l), m.tables(r));
                    if edges.is_empty() {
                        continue; // never implement a cross product
                    }
                    let (cl, cr, co) = (m.groups[l].card, m.groups[r].card, m.groups[g].card);
                    if req.is_none() {
                        out.push((
                            5,
                            none(POp::Hash, vec![(l, None), (r, None)]),
                            cost::hash_join(cl, cr, co),
                        ));
                        out.push((
                            1,
                            none(POp::NestedLoop, vec![(l, None), (r, None)]),
                            cost::nested_loop(cl, cr, co),
                        ));
                    }
                    for (lc, rc) in edges {
                        if req.is_none() || req == Some(lc) || req == Some(rc) {
                            // MergeJoin REQUIRES both inputs sorted on its keys and DELIVERS that order
                            let pe =
                                none(POp::Merge { lc, rc }, vec![(l, Some(lc)), (r, Some(rc))]);
                            out.push((3, pe, cost::merge_join(cl, cr, co)));
                        }
                    }
                }
            }
        }
        out
    }

    fn scan_candidates(&self, t: usize, fm: u32, req: Req, out: &mut Vec<(u32, PExpr, f64)>) {
        let q = self.memo.q;
        if req.is_none() {
            out.push((
                4,
                PExpr {
                    op: POp::Seq { t, fm },
                    kids: vec![],
                },
                cost::seq_scan(q, t),
            ));
        }
        if req.is_none() || req == Some(col_id(t, 0)) {
            out.push((
                3,
                PExpr {
                    op: POp::Index { t, fm },
                    kids: vec![],
                },
                cost::index_scan(q, t, fm),
            ));
        }
    }

    // ----- ApplyRule: transformation rules with pattern bindings

    fn add_expr(&mut self, op: LOp) -> GroupId {
        let (g, new) = self.memo.insert(op);
        if let Some(i) = new
            && self.memo.groups[g].explored
        {
            self.push(Task::ExploreExpr(g, i));
        }
        g
    }
    fn wrap(&mut self, mask: u32, g: GroupId) -> GroupId {
        if mask == 0 {
            g
        } else {
            self.add_expr(LOp::Select(mask, g))
        }
    }

    pub(crate) fn apply_rule(&mut self, g: GroupId, i: usize, rule: Rule) {
        *self.applied.entry((g, i, rule)).or_insert(0) += 1;
        self.stats.rule_fires += 1;
        let q = self.memo.q;
        let op = self.memo.groups[g].exprs[i];
        let mut out = vec![];
        match (rule, op) {
            (Rule::Commute, LOp::Join(l, r)) => out.push(LOp::Join(r, l)),
            // Join(Join(A,B),C) -> Join(A, Join(B,C)): bind every Join expression of the left input group
            (Rule::Assoc, LOp::Join(x, c)) => {
                for inner in self.memo.groups[x].exprs.clone() {
                    if let LOp::Join(a, b) = inner {
                        if q.edges_between(self.memo.tables(b), self.memo.tables(c))
                            .is_empty()
                        {
                            continue; // B-C would be a cross product
                        }
                        let bc = self.add_expr(LOp::Join(b, c));
                        out.push(LOp::Join(a, bc));
                    }
                }
            }
            // Select(m, Join(L,R)) -> Join(Select(m_L, L), Select(m_R, R))
            (Rule::Push, LOp::Select(m, c)) => {
                for inner in self.memo.groups[c].exprs.clone() {
                    if let LOp::Join(l, r) = inner {
                        let (ml, mr) = (
                            m & q.filters_of(self.memo.tables(l)),
                            m & q.filters_of(self.memo.tables(r)),
                        );
                        let (nl, nr) = (self.wrap(ml, l), self.wrap(mr, r));
                        out.push(LOp::Join(nl, nr));
                    }
                }
            }
            // Select(m1, Select(m2, X)) -> Select(m1|m2, X)
            (Rule::Merge, LOp::Select(m1, c)) => {
                for inner in self.memo.groups[c].exprs.clone() {
                    if let LOp::Select(m2, c2) = inner {
                        out.push(LOp::Select(m1 | m2, c2));
                    }
                }
            }
            _ => unreachable!("rule applied to an expression it does not match"),
        }
        for o in out {
            let (g2, new) = self.memo.insert(o);
            assert_eq!(
                g2, g,
                "a rule must produce an equivalent expression: same group"
            );
            if let Some(j) = new {
                self.push(Task::ExploreExpr(g, j));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_listed_in_ascending_promise() {
        let p: Vec<u32> = RULES.iter().map(|r| r.promise()).collect();
        assert!(p.windows(2).all(|w| w[0] < w[1]), "{p:?}");
    }

    #[test]
    fn each_rule_matches_only_its_root_operator() {
        assert!(Rule::Commute.matches(&LOp::Join(0, 1)) && !Rule::Commute.matches(&LOp::Get(0)));
        assert!(Rule::Push.matches(&LOp::Select(1, 0)) && !Rule::Push.matches(&LOp::Join(0, 1)));
    }
}
