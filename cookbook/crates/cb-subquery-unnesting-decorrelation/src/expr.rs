//! Values, expressions and aggregates with SQL's three-valued logic. A value is `Option<i64>` (None is NULL), and a
//! boolean is Some(1), Some(0) or None (UNKNOWN). `Outer(j)` reads column j of the outer row of the enclosing
//! dependent join. `AggFn::empty` is the aggregate over an empty input: the value the COUNT bug loses.

use std::collections::BTreeSet;
use std::fmt;

pub(crate) type V = Option<i64>; // None = SQL NULL
pub(crate) type Row = Vec<V>;

// ---------- expressions with three-valued logic ----------
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
impl Op {
    fn test(self, x: i64, y: i64) -> bool {
        match self {
            Op::Eq => x == y,
            Op::Ne => x != y,
            Op::Lt => x < y,
            Op::Le => x <= y,
            Op::Gt => x > y,
            Op::Ge => x >= y,
        }
    }
    fn sym(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "<>",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Col(usize),   // column of the current row
    Outer(usize), // column of the outer row of the enclosing dependent join ($j)
    Lit(V),
    Cmp(Op, Box<Expr>, Box<Expr>), // NULL if either side is NULL
    NullEq(Box<Expr>, Box<Expr>),  // IS NOT DISTINCT FROM: NULL equals NULL, never UNKNOWN
    And(Vec<Expr>),                // FALSE dominates UNKNOWN
    // No shape builds a NOT: NOT IN is BOOL_AND over `<>` and NOT EXISTS is an anti join, because a plain NOT over
    // a subquery's UNKNOWN is exactly the pitfall the checks show. The variant stays so the language is complete.
    #[allow(dead_code)]
    Not(Box<Expr>),
    IsNull(Box<Expr>),
    Case(Box<Expr>, Box<Expr>, Box<Expr>), // CASE WHEN c THEN t ELSE f END (c must be TRUE)
}
use Expr::*;

pub(crate) fn col(i: usize) -> Expr {
    Col(i)
}
pub(crate) fn outer(j: usize) -> Expr {
    Outer(j)
}
pub(crate) fn lit(v: i64) -> Expr {
    Lit(Some(v))
}
pub(crate) fn cmp(op: Op, a: Expr, b: Expr) -> Expr {
    Cmp(op, Box::new(a), Box::new(b))
}
pub(crate) fn null_eq(a: Expr, b: Expr) -> Expr {
    NullEq(Box::new(a), Box::new(b))
}

/// Booleans are Some(1) / Some(0) / None (UNKNOWN); a Select keeps a row only when its predicate is exactly TRUE.
pub(crate) fn eval(e: &Expr, row: &[V], outer_row: &[V]) -> V {
    match e {
        Col(i) => row[*i],
        Outer(j) => outer_row[*j],
        Lit(v) => *v,
        Cmp(op, a, b) => match (eval(a, row, outer_row), eval(b, row, outer_row)) {
            (Some(x), Some(y)) => Some(op.test(x, y) as i64),
            _ => None,
        },
        NullEq(a, b) => Some((eval(a, row, outer_row) == eval(b, row, outer_row)) as i64),
        And(es) => {
            let mut unknown = false;
            for e in es {
                match eval(e, row, outer_row) {
                    Some(0) => return Some(0),
                    None => unknown = true,
                    _ => {}
                }
            }
            if unknown { None } else { Some(1) }
        }
        Not(a) => eval(a, row, outer_row).map(|x| 1 - x),
        IsNull(a) => Some(eval(a, row, outer_row).is_none() as i64),
        Case(c, t, f) => {
            if eval(c, row, outer_row) == Some(1) {
                eval(t, row, outer_row)
            } else {
                eval(f, row, outer_row)
            }
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Col(i) => write!(f, "#{i}"),
            Outer(j) => write!(f, "${j}"),
            Lit(None) => write!(f, "NULL"),
            Lit(Some(v)) => write!(f, "{v}"),
            Cmp(op, a, b) => write!(f, "{a} {} {b}", op.sym()),
            NullEq(a, b) => write!(f, "{a} IS NOT DISTINCT FROM {b}"),
            And(es) if es.is_empty() => write!(f, "true"),
            And(es) => {
                let parts: Vec<String> = es.iter().map(|e| e.to_string()).collect();
                write!(f, "{}", parts.join(" AND "))
            }
            Not(a) => write!(f, "NOT ({a})"),
            IsNull(a) => write!(f, "{a} IS NULL"),
            Case(c, t, e) => write!(f, "CASE WHEN {c} THEN {t} ELSE {e} END"),
        }
    }
}

/// Rewrite column and outer references (used when pushing a dependent join down: outer refs become columns of the domain D).
pub(crate) fn remap(e: &Expr, cm: &dyn Fn(usize) -> usize, om: &dyn Fn(usize) -> Expr) -> Expr {
    let r = |x: &Expr| Box::new(remap(x, cm, om));
    match e {
        Col(i) => Col(cm(*i)),
        Outer(j) => om(*j),
        Lit(v) => Lit(*v),
        Cmp(o, a, b) => Cmp(*o, r(a), r(b)),
        NullEq(a, b) => NullEq(r(a), r(b)),
        And(es) => And(es.iter().map(|x| remap(x, cm, om)).collect()),
        Not(a) => Not(r(a)),
        IsNull(a) => IsNull(r(a)),
        Case(c, t, f) => Case(r(c), r(t), r(f)),
    }
}

pub(crate) fn expr_outers(e: &Expr, out: &mut BTreeSet<usize>) {
    match e {
        Outer(j) => {
            out.insert(*j);
        }
        Cmp(_, a, b) | NullEq(a, b) => {
            expr_outers(a, out);
            expr_outers(b, out);
        }
        And(es) => es.iter().for_each(|x| expr_outers(x, out)),
        Not(a) | IsNull(a) => expr_outers(a, out),
        Case(c, t, f) => {
            expr_outers(c, out);
            expr_outers(t, out);
            expr_outers(f, out);
        }
        Col(_) | Lit(_) => {}
    }
}

// ---------- aggregates ----------
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum AggFn {
    CountStar,
    Count,
    Sum,
    Min,
    Max,
    BoolOr, // SQL EVERY/BOOL_OR with 3VL: any TRUE -> TRUE, else any NULL -> NULL, else FALSE (empty -> FALSE)
    BoolAnd, // any FALSE -> FALSE, else any NULL -> NULL, else TRUE (empty -> TRUE)
}
impl AggFn {
    pub(crate) fn finish(self, vals: &[V]) -> V {
        let nn: Vec<i64> = vals.iter().flatten().copied().collect();
        match self {
            AggFn::CountStar => Some(vals.len() as i64),
            AggFn::Count => Some(nn.len() as i64),
            AggFn::Sum => (!nn.is_empty()).then(|| nn.iter().sum()),
            AggFn::Min => nn.iter().min().copied(),
            AggFn::Max => nn.iter().max().copied(),
            AggFn::BoolOr if vals.contains(&Some(1)) => Some(1),
            AggFn::BoolOr => {
                if vals.contains(&None) {
                    None
                } else {
                    Some(0)
                }
            }
            AggFn::BoolAnd if vals.contains(&Some(0)) => Some(0),
            AggFn::BoolAnd => {
                if vals.contains(&None) {
                    None
                } else {
                    Some(1)
                }
            }
        }
    }
    /// Value over the EMPTY input: the thing the COUNT bug loses.
    pub(crate) fn empty(self) -> V {
        self.finish(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(e: &Expr) -> V {
        eval(e, &[Some(1), None], &[Some(7)])
    }

    #[test]
    fn false_dominates_unknown_in_and() {
        let unknown = cmp(Op::Eq, col(1), lit(0));
        let falsy = cmp(Op::Eq, col(0), lit(2));
        assert_eq!(ev(&And(vec![unknown.clone(), falsy])), Some(0));
        assert_eq!(ev(&And(vec![unknown.clone(), lit(1)])), None);
        assert_eq!(ev(&Not(Box::new(unknown))), None, "NOT UNKNOWN is UNKNOWN");
    }

    #[test]
    fn null_safe_equality_never_returns_unknown() {
        assert_eq!(ev(&null_eq(col(1), Lit(None))), Some(1));
        assert_eq!(ev(&null_eq(col(1), col(0))), Some(0));
        assert_eq!(ev(&cmp(Op::Eq, col(1), Lit(None))), None);
        assert_eq!(
            ev(&cmp(Op::Lt, col(0), outer(0))),
            Some(1),
            "$0 reads the outer row"
        );
    }

    #[test]
    fn aggregates_over_the_empty_set_are_what_the_count_bug_loses() {
        assert_eq!(AggFn::CountStar.empty(), Some(0));
        assert_eq!(AggFn::Count.empty(), Some(0));
        assert_eq!(AggFn::Sum.empty(), None);
        assert_eq!(AggFn::BoolOr.empty(), Some(0));
        assert_eq!(AggFn::BoolAnd.empty(), Some(1));
        assert_eq!(AggFn::BoolAnd.finish(&[Some(1), None]), None);
    }
}
