//! Stage 3a, the logical plan: Scan, Filter, Cross, Join and Project, and the declarative `Query` with its naive
//! plan, Project(Filter(pred, Cross(Cross(t0, t1), t2) ...)).

use crate::catalog::{Catalog, ColRef};
use crate::expr::Expr;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Logical {
    Scan(usize),
    Filter(Expr, Box<Logical>),
    Cross(Box<Logical>, Box<Logical>),
    Join(Expr, Box<Logical>, Box<Logical>),
    Project(Vec<ColRef>, Box<Logical>),
}
use Logical as L;

pub(crate) fn bx(l: Logical) -> Box<Logical> {
    Box::new(l)
}

pub(crate) fn lschema(l: &Logical, cat: &Catalog) -> Vec<ColRef> {
    match l {
        L::Scan(t) => (0..cat.tables[*t].cols.len())
            .map(|c| ColRef { t: *t, c })
            .collect(),
        L::Filter(_, x) => lschema(x, cat),
        L::Cross(a, b) | L::Join(_, a, b) => [lschema(a, cat), lschema(b, cat)].concat(),
        L::Project(cols, _) => cols.clone(),
    }
}
/// Tables scanned below a node (a bitmask); used to decide where a predicate may sink.
pub(crate) fn ltables(l: &Logical) -> u32 {
    match l {
        L::Scan(t) => 1 << t,
        L::Filter(_, x) | L::Project(_, x) => ltables(x),
        L::Cross(a, b) | L::Join(_, a, b) => ltables(a) | ltables(b),
    }
}

/// Declarative query: SELECT out FROM tables WHERE pred. The NAIVE plan is Project(Filter(pred, Cross(Cross(t0,t1),t2)...)).
pub struct Query {
    pub tables: Vec<usize>,
    pub pred: Expr,
    pub out: Vec<ColRef>,
}

pub(crate) fn naive_logical(q: &Query) -> Logical {
    let from = q.tables[1..].iter().fold(L::Scan(q.tables[0]), |acc, &t| {
        L::Cross(bx(acc), bx(L::Scan(t)))
    });
    L::Project(q.out.clone(), bx(L::Filter(q.pred.clone(), bx(from))))
}
