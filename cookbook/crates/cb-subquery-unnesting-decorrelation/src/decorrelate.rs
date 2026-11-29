//! The decorrelator (Neumann and Kemper, "Unnesting Arbitrary Queries"). It builds the domain D of distinct outer
//! bindings, pushes the dependent join down through the subquery until no outer reference is left, and joins the result
//! back on null-safe equality. A scalar aggregate gets the COUNT-bug fix: a left join and a marker column.

use crate::expr::Expr::*;
use crate::expr::{AggFn, Expr, col, lit, null_eq, remap};
use crate::plan::Plan::*;
use crate::plan::{Kind, Plan, bx, correlated, outer_cols};

struct Decorrelator {
    /// false reproduces the classic COUNT bug (inner join of the grouped result): kept only to demonstrate the failure.
    count_fix: bool,
}

impl Decorrelator {
    /// Remove every DepJoin from the plan (bottom-up).
    fn unnest(&self, p: &Plan) -> Plan {
        let u = |c: &Plan| bx(self.unnest(c));
        match p {
            Scan(t) => Scan(*t),
            Select(e, c) => Select(e.clone(), u(c)),
            Project(es, c) => Project(es.clone(), u(c)),
            Distinct(c) => Distinct(u(c)),
            Union(a, b) => Union(u(a), u(b)),
            Agg { group, aggs, input } => Agg {
                group: group.clone(),
                aggs: aggs.clone(),
                input: u(input),
            },
            Join { kind, cond, l, r } => Join {
                kind: *kind,
                cond: cond.clone(),
                l: u(l),
                r: u(r),
            },
            DepJoin { kind, l, r } => self.dependent_join(*kind, self.unnest(l), self.unnest(r)),
        }
    }

    /// DepJoin(L, X) -> Join(L, pd(D, X)) on the null-safe equality of the bindings.
    fn dependent_join(&self, kind: Kind, l: Plan, x: Plan) -> Plan {
        let cols: Vec<usize> = outer_cols(&x).into_iter().collect();
        let (nl, ax, k) = (l.arity(), x.arity(), cols.len());
        if cols.is_empty() {
            // Not actually correlated: a plain join.
            return Join {
                kind,
                cond: lit(1),
                l: bx(l),
                r: bx(x),
            };
        }
        // The domain: distinct outer bindings. Evaluating X once per binding is what turns |L| executions into one.
        let d = Distinct(bx(Project(
            cols.iter().map(|&c| col(c)).collect(),
            bx(l.clone()),
        )));
        let pushed = self.pd(&d, &cols, &x);
        let cond = And((0..k).map(|i| null_eq(col(cols[i]), col(nl + i))).collect());
        let j = Join {
            kind,
            cond,
            l: bx(l),
            r: bx(pushed),
        };
        match kind {
            // Inner/Left output is [L | D | X]: drop the binding columns again.
            Kind::Inner | Kind::Left => {
                let keep = (0..nl).chain(nl + k..nl + k + ax).map(col).collect();
                Project(keep, bx(j))
            }
            Kind::Semi | Kind::Anti => j,
        }
    }

    /// Push the dependent join with domain `d` down through `x`. Output columns: [D (k) | X].
    fn pd(&self, d: &Plan, cols: &[usize], x: &Plan) -> Plan {
        let k = cols.len();
        let pos = |j: usize| {
            cols.iter()
                .position(|&c| c == j)
                .expect("outer col in domain")
        };
        if !correlated(x) {
            return Join {
                kind: Kind::Inner,
                cond: lit(1),
                l: bx(d.clone()),
                r: bx(x.clone()),
            };
        }
        let rw = |e: &Expr| remap(e, &|i| i + k, &|j| Col(pos(j)));
        let prefix = || (0..k).map(col);
        match x {
            Select(p, y) => Select(rw(p), bx(self.pd(d, cols, y))),
            Project(es, y) => {
                let out = prefix().chain(es.iter().map(rw)).collect();
                Project(out, bx(self.pd(d, cols, y)))
            }
            Join {
                kind: Kind::Inner,
                cond,
                l,
                r,
            } => {
                // Both sides carry the binding; join them on it (null-safe) and keep one copy.
                let (al, ar) = (l.arity(), r.arity());
                let c = remap(cond, &|i| if i < al { i + k } else { i + 2 * k }, &|j| {
                    Col(pos(j))
                });
                let same = (0..k).map(|i| null_eq(col(i), col(k + al + i)));
                let j = Join {
                    kind: Kind::Inner,
                    cond: And(std::iter::once(c).chain(same).collect()),
                    l: bx(self.pd(d, cols, l)),
                    r: bx(self.pd(d, cols, r)),
                };
                let keep = (0..k + al)
                    .chain(2 * k + al..2 * k + al + ar)
                    .map(col)
                    .collect();
                Project(keep, bx(j))
            }
            Agg { group, aggs, input } => {
                let inner = self.pd(d, cols, input);
                let g2: Vec<usize> = (0..k).chain(group.iter().map(|g| g + k)).collect();
                let mut a2: Vec<(AggFn, Expr)> = aggs.iter().map(|(f, e)| (*f, rw(e))).collect();
                if !group.is_empty() {
                    return Agg {
                        group: g2,
                        aggs: a2,
                        input: bx(inner),
                    };
                }
                // Scalar aggregate: bindings with no matching inner row have NO group here.
                if !self.count_fix {
                    return Agg {
                        group: g2,
                        aggs: a2,
                        input: bx(inner),
                    }; // COUNT bug: those bindings vanish
                }
                let na = aggs.len();
                a2.push((AggFn::CountStar, lit(1))); // marker: non-NULL iff the binding has a group
                let grouped = Agg {
                    group: g2,
                    aggs: a2,
                    input: bx(inner),
                };
                let cond = And((0..k).map(|i| null_eq(col(i), col(k + i))).collect());
                let j = Join {
                    kind: Kind::Left,
                    cond,
                    l: bx(d.clone()),
                    r: bx(grouped),
                };
                let marker = 2 * k + na;
                let fixed = aggs.iter().enumerate().map(|(i, (f, _))| {
                    Case(
                        Box::new(IsNull(Box::new(col(marker)))),
                        Box::new(Lit(f.empty())),
                        Box::new(col(2 * k + i)),
                    )
                });
                Project(prefix().chain(fixed).collect(), bx(j))
            }
            Union(a, b) => Union(bx(self.pd(d, cols, a)), bx(self.pd(d, cols, b))),
            Distinct(y) => Distinct(bx(self.pd(d, cols, y))),
            other => panic!("pd: unsupported operator {other:?}"),
        }
    }
}

/// Post-pass: Select over an inner join is just a stronger join condition, which exposes equi-keys to the hash join.
fn merge_selects(p: &Plan) -> Plan {
    let m = |c: &Plan| bx(merge_selects(c));
    match p {
        Scan(t) => Scan(*t),
        Select(e, c) => match merge_selects(c) {
            Join {
                kind: Kind::Inner,
                cond,
                l,
                r,
            } => Join {
                kind: Kind::Inner,
                cond: And(vec![cond, e.clone()]),
                l,
                r,
            },
            other => Select(e.clone(), bx(other)),
        },
        Project(es, c) => Project(es.clone(), m(c)),
        Distinct(c) => Distinct(m(c)),
        Union(a, b) => Union(m(a), m(b)),
        Agg { group, aggs, input } => Agg {
            group: group.clone(),
            aggs: aggs.clone(),
            input: m(input),
        },
        Join { kind, cond, l, r } => Join {
            kind: *kind,
            cond: cond.clone(),
            l: m(l),
            r: m(r),
        },
        DepJoin { kind, l, r } => DepJoin {
            kind: *kind,
            l: m(l),
            r: m(r),
        },
    }
}

pub(crate) fn unnested(p: &Plan, count_fix: bool) -> Plan {
    merge_selects(&Decorrelator { count_fix }.unnest(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{Db, run};
    use crate::expr::{AggFn, outer};
    use crate::plan::has_depjoin;

    #[test]
    fn an_uncorrelated_dependent_join_becomes_a_plain_join() {
        let p = DepJoin {
            kind: Kind::Semi,
            l: bx(Scan(0)),
            r: bx(Scan(1)),
        };
        let u = unnested(&p, true);
        assert!(
            matches!(
                u,
                Join {
                    kind: Kind::Semi,
                    ..
                }
            ) && !has_depjoin(&u)
        );
    }

    #[test]
    fn a_null_outer_value_still_finds_its_own_sub_result() {
        // SELECT r.*, (SELECT COUNT(*) FROM S WHERE s.c IS NOT DISTINCT FROM r.a): the NULL binding must count 1.
        let x = Select(null_eq(col(0), outer(0)), bx(Scan(1)));
        let p = DepJoin {
            kind: Kind::Inner,
            l: bx(Scan(0)),
            r: bx(Agg {
                group: vec![],
                aggs: vec![(AggFn::CountStar, col(0))],
                input: bx(x),
            }),
        };
        let db = Db {
            t: [
                vec![vec![None, Some(1)], vec![Some(5), Some(2)]],
                vec![vec![None, Some(9)]],
            ],
        };
        let want = vec![
            vec![None, Some(1), Some(1)],
            vec![Some(5), Some(2), Some(0)],
        ];
        assert_eq!(run(&p, &db).0, want);
        assert_eq!(run(&unnested(&p, true), &db).0, want);
    }
}
