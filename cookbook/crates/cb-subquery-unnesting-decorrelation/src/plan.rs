//! The plan algebra: Scan, Select, Project, Join (inner, left, semi, anti), Aggregate, Union, Distinct, and the
//! DEPENDENT JOIN `DepJoin`, which evaluates its right side once per row of its left side. Also the helpers that find
//! outer references, and an EXPLAIN-style printer.

use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Inner,
    Left,
    Semi,
    Anti,
}

#[derive(Clone, Debug)]
pub(crate) enum Plan {
    Scan(usize), // 0 = R(a, b), 1 = S(c, d)
    Select(Expr, Box<Plan>),
    Project(Vec<Expr>, Box<Plan>),
    Join {
        kind: Kind,
        cond: Expr,
        l: Box<Plan>,
        r: Box<Plan>,
    },
    DepJoin {
        kind: Kind,
        l: Box<Plan>,
        r: Box<Plan>,
    },
    Agg {
        group: Vec<usize>,
        aggs: Vec<(AggFn, Expr)>,
        input: Box<Plan>,
    },
    Union(Box<Plan>, Box<Plan>),
    Distinct(Box<Plan>),
}
use crate::expr::AggFn;
use crate::expr::Expr;
use crate::expr::expr_outers;
use Plan::*;

pub(crate) fn bx(p: Plan) -> Box<Plan> {
    Box::new(p)
}

impl Plan {
    pub(crate) fn arity(&self) -> usize {
        match self {
            Scan(_) => 2,
            Select(_, c) | Distinct(c) => c.arity(),
            Project(es, _) => es.len(),
            Join { kind, l, r, .. } | DepJoin { kind, l, r } => match kind {
                Kind::Inner | Kind::Left => l.arity() + r.arity(),
                Kind::Semi | Kind::Anti => l.arity(),
            },
            Agg { group, aggs, .. } => group.len() + aggs.len(),
            Union(a, _) => a.arity(),
        }
    }
    fn children(&self) -> Vec<&Plan> {
        match self {
            Scan(_) => vec![],
            Select(_, c) | Project(_, c) | Distinct(c) => vec![c],
            Agg { input, .. } => vec![input],
            Join { l, r, .. } | DepJoin { l, r, .. } => vec![l, r],
            Union(a, b) => vec![a, b],
        }
    }
    fn exprs(&self) -> Vec<&Expr> {
        match self {
            Select(e, _) => vec![e],
            Project(es, _) => es.iter().collect(),
            Join { cond, .. } => vec![cond],
            Agg { aggs, .. } => aggs.iter().map(|(_, e)| e).collect(),
            _ => vec![],
        }
    }
}

pub(crate) fn outer_cols(p: &Plan) -> BTreeSet<usize> {
    let mut s = BTreeSet::new();
    p.exprs().into_iter().for_each(|e| expr_outers(e, &mut s));
    for c in p.children() {
        s.extend(outer_cols(c));
    }
    s
}
pub(crate) fn correlated(p: &Plan) -> bool {
    !outer_cols(p).is_empty()
}
pub(crate) fn has_depjoin(p: &Plan) -> bool {
    matches!(p, DepJoin { .. }) || p.children().into_iter().any(has_depjoin)
}

/// EXPLAIN-style plan tree.
fn explain(p: &Plan, ind: usize, out: &mut String) {
    let pad = "  ".repeat(ind);
    let tname = |t: &usize| if *t == 0 { "R(a,b)" } else { "S(c,d)" };
    let line = match p {
        Scan(t) => format!("Scan {}", tname(t)),
        Select(e, _) => format!("Select [{e}]"),
        Project(es, _) => {
            let v: Vec<String> = es.iter().map(|e| e.to_string()).collect();
            format!("Project [{}]", v.join(", "))
        }
        Join { kind, cond, .. } => format!("Join {kind:?} [{cond}]"),
        DepJoin { kind, .. } => format!("DependentJoin {kind:?}"),
        Agg { group, aggs, .. } => {
            let v: Vec<String> = aggs.iter().map(|(f, e)| format!("{f:?}({e})")).collect();
            format!("Aggregate group={group:?} [{}]", v.join(", "))
        }
        Union(..) => "UnionAll".to_string(),
        Distinct(_) => "Distinct".to_string(),
    };
    out.push_str(&format!("{pad}{line}\n"));
    for c in p.children() {
        explain(c, ind + 1, out);
    }
}
pub(crate) fn show(title: &str, p: &Plan) {
    let mut s = String::new();
    explain(p, 1, &mut s);
    println!("  {title}:\n{s}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{Op, cmp, col, outer};

    #[test]
    fn semi_and_anti_joins_keep_only_the_left_columns() {
        let dep = |kind| DepJoin {
            kind,
            l: bx(Scan(0)),
            r: bx(Scan(1)),
        };
        assert_eq!(dep(Kind::Inner).arity(), 4);
        assert_eq!(dep(Kind::Semi).arity(), 2);
        assert_eq!(dep(Kind::Anti).arity(), 2);
    }

    #[test]
    fn outer_references_are_found_anywhere_below() {
        let x = Select(cmp(Op::Eq, col(0), outer(1)), bx(Scan(1)));
        let p = Project(vec![col(0)], bx(x));
        assert_eq!(outer_cols(&p).into_iter().collect::<Vec<_>>(), vec![1]);
        assert!(correlated(&p) && !correlated(&Scan(0)));
        assert!(has_depjoin(&Distinct(bx(DepJoin {
            kind: Kind::Semi,
            l: bx(Scan(0)),
            r: bx(p)
        }))));
    }
}
