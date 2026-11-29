//! The data model every engine shares: columnar tables, SQL values (`Option<i64>`, NULL is `None`), expressions with
//! three-valued logic, and query plans (scan, filter, project, hash join, plus an optional GROUP BY on top).
//! Division by zero yields NULL here (real SQL raises an error).

use std::rc::Rc;

pub(crate) type V = Option<i64>; // NULL is None; booleans are Some(0) / Some(1)
pub(crate) const TRUE: V = Some(1);
pub(crate) const FALSE: V = Some(0);

pub(crate) struct Table {
    pub(crate) cols: Vec<Vec<V>>, // columnar
    pub(crate) rows: usize,
}
pub(crate) type Db = Vec<Rc<Table>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Expr {
    Col(usize),
    Lit(V),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    IsNull(Box<Expr>),
}

pub(crate) fn and3(a: V, b: V) -> V {
    match (a, b) {
        (Some(0), _) | (_, Some(0)) => FALSE,
        (Some(_), Some(_)) => TRUE,
        _ => None,
    }
}
pub(crate) fn or3(a: V, b: V) -> V {
    match (a, b) {
        (Some(x), _) if x != 0 => TRUE,
        (_, Some(y)) if y != 0 => TRUE,
        (Some(_), Some(_)) => FALSE,
        _ => None,
    }
}
pub(crate) fn not3(a: V) -> V {
    a.map(|x| (x == 0) as i64)
}
#[inline]
pub(crate) fn arith(a: V, b: V, f: impl Fn(i64, i64) -> V) -> V {
    match (a, b) {
        (Some(x), Some(y)) => f(x, y),
        _ => None,
    }
}
pub(crate) fn f_add(x: i64, y: i64) -> V {
    Some(x.wrapping_add(y))
}
pub(crate) fn f_sub(x: i64, y: i64) -> V {
    Some(x.wrapping_sub(y))
}
pub(crate) fn f_mul(x: i64, y: i64) -> V {
    Some(x.wrapping_mul(y))
}
pub(crate) fn f_mod(x: i64, y: i64) -> V {
    x.checked_rem(y) // None (NULL) for y == 0
}
pub(crate) fn apply(op: BinOp, a: V, b: V) -> V {
    match op {
        BinOp::Add => arith(a, b, f_add),
        BinOp::Sub => arith(a, b, f_sub),
        BinOp::Mul => arith(a, b, f_mul),
        BinOp::Mod => arith(a, b, f_mod),
        BinOp::Eq => arith(a, b, |x, y| Some((x == y) as i64)),
        BinOp::Ne => arith(a, b, |x, y| Some((x != y) as i64)),
        BinOp::Lt => arith(a, b, |x, y| Some((x < y) as i64)),
        BinOp::Le => arith(a, b, |x, y| Some((x <= y) as i64)),
        BinOp::Gt => arith(a, b, |x, y| Some((x > y) as i64)),
        BinOp::Ge => arith(a, b, |x, y| Some((x >= y) as i64)),
        BinOp::And => and3(a, b),
        BinOp::Or => or3(a, b),
    }
}
pub(crate) fn bin(op: BinOp, a: Expr, b: Expr) -> Expr {
    Expr::Bin(op, Box::new(a), Box::new(b))
}
/// The reference semantics: no short-circuit, no folding. Used by the oracle and by the folder (on constants only).
pub(crate) fn eval_ref(e: &Expr, row: &[V]) -> V {
    match e {
        Expr::Col(i) => row[*i],
        Expr::Lit(v) => *v,
        Expr::Bin(op, a, b) => apply(*op, eval_ref(a, row), eval_ref(b, row)),
        Expr::Not(a) => not3(eval_ref(a, row)),
        Expr::IsNull(a) => Some(eval_ref(a, row).is_none() as i64),
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Plan {
    Scan(usize),
    Filter(Box<Plan>, Expr),
    Project(Box<Plan>, Vec<Expr>),
    /// Inner equi-join. Output columns = probe columns followed by build columns. NULL keys never match.
    Join {
        build: Box<Plan>,
        probe: Box<Plan>,
        build_key: usize,
        probe_key: usize,
    },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AggFn {
    CountStar,
    Count,
    Sum,
    Min,
    Max,
}
#[derive(Clone, Debug)]
pub(crate) struct Agg {
    pub(crate) group: Vec<usize>,
    pub(crate) aggs: Vec<(AggFn, Expr)>,
}
#[derive(Clone, Debug)]
pub(crate) struct Query {
    pub(crate) plan: Plan,
    pub(crate) agg: Option<Agg>,
}

pub(crate) fn width(p: &Plan, db: &Db) -> usize {
    match p {
        Plan::Scan(t) => db[*t].cols.len(),
        Plan::Filter(c, _) => width(c, db),
        Plan::Project(_, es) => es.len(),
        Plan::Join { build, probe, .. } => width(build, db) + width(probe, db),
    }
}
pub(crate) fn count_ops(p: &Plan) -> (usize, usize) {
    // (scans, joins)
    match p {
        Plan::Scan(_) => (1, 0),
        Plan::Filter(c, _) | Plan::Project(c, _) => count_ops(c),
        Plan::Join { build, probe, .. } => {
            let (a, b) = (count_ops(build), count_ops(probe));
            (a.0 + b.0, a.1 + b.1 + 1)
        }
    }
}
fn conjuncts(e: &Expr, out: &mut Vec<Expr>) {
    match e {
        Expr::Bin(BinOp::And, a, b) => {
            conjuncts(a, out);
            conjuncts(b, out);
        }
        other => out.push(other.clone()),
    }
}
pub(crate) fn split(e: &Expr) -> Vec<Expr> {
    let mut v = vec![];
    conjuncts(e, &mut v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn and_or_follow_sql_three_valued_logic() {
        // FALSE decides an AND and TRUE decides an OR, even next to NULL; otherwise NULL wins.
        assert_eq!(and3(None, FALSE), FALSE);
        assert_eq!(and3(None, TRUE), None);
        assert_eq!(or3(None, TRUE), TRUE);
        assert_eq!(or3(None, FALSE), None);
        assert_eq!(not3(None), None);
    }

    #[test]
    fn a_comparison_with_null_is_null_and_mod_by_zero_is_null() {
        assert_eq!(apply(BinOp::Lt, None, Some(1)), None);
        assert_eq!(apply(BinOp::Eq, None, None), None);
        assert_eq!(apply(BinOp::Mod, Some(7), Some(0)), None);
        assert_eq!(apply(BinOp::Mod, Some(7), Some(3)), Some(1));
    }

    #[test]
    fn split_flattens_nested_ands_in_order() {
        let c = |i| bin(BinOp::Lt, Expr::Col(i), Expr::Lit(Some(1)));
        let e = bin(BinOp::And, bin(BinOp::And, c(0), c(1)), c(2));
        assert_eq!(split(&e), vec![c(0), c(1), c(2)]);
        let or = bin(BinOp::Or, c(0), c(1));
        assert_eq!(split(&or), vec![or.clone()], "an OR is one conjunct");
    }
}
