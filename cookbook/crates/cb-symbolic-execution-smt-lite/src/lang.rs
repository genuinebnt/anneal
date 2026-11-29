//! The object language: integer variables, linear arithmetic, `if`, `while`, `assume` and `assert`. Builders
//! (`v`, `k`, `add`, `lt`, `iff`, ...) write programs, and `to_f` turns a condition into a formula over the
//! current symbolic values.

use crate::formula::{F, Lin, eq0, f_and, f_or, le};

#[derive(Clone, Debug)]
pub enum Expr {
    Const(i64),
    Var(usize),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Scale(i64, Box<Expr>), // multiplication by a constant keeps everything linear
}
#[derive(Clone, Copy, Debug)]
pub enum Rel {
    Lt,
    Le,
    Eq,
    Ne,
    Gt,
    Ge,
}
#[derive(Clone, Debug)]
pub enum Cond {
    Cmp(Expr, Rel, Expr),
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Not(Box<Cond>),
}
#[derive(Clone, Debug)]
pub enum Stmt {
    Assign(usize, Expr),
    If(Cond, Vec<Stmt>, Vec<Stmt>),
    While(Cond, Vec<Stmt>),
    Assert(usize, Cond),
    Assume(Cond),
}

/// A program: its inputs are variables `0..nin` with the given ranges, its locals follow and start at zero.
/// Build one with `prog`.
pub struct Program {
    pub(crate) name: &'static str,
    pub(crate) nin: usize,
    pub(crate) nloc: usize,
    pub(crate) bounds: Vec<(i64, i64)>, // input ranges
    pub(crate) body: Vec<Stmt>,
}

pub fn v(i: usize) -> Expr {
    Expr::Var(i)
}
pub fn k(c: i64) -> Expr {
    Expr::Const(c)
}
pub fn add(a: Expr, b: Expr) -> Expr {
    Expr::Add(Box::new(a), Box::new(b))
}
pub fn sub(a: Expr, b: Expr) -> Expr {
    Expr::Sub(Box::new(a), Box::new(b))
}
pub fn mul(c: i64, a: Expr) -> Expr {
    Expr::Scale(c, Box::new(a))
}
pub fn cmp(a: Expr, r: Rel, b: Expr) -> Cond {
    Cond::Cmp(a, r, b)
}
pub fn lt(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Lt, b)
}
pub fn leq(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Le, b)
}
pub fn eq(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Eq, b)
}
pub fn ne(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Ne, b)
}
pub fn gt(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Gt, b)
}
pub fn ge(a: Expr, b: Expr) -> Cond {
    cmp(a, Rel::Ge, b)
}
pub fn cand(a: Cond, b: Cond) -> Cond {
    Cond::And(Box::new(a), Box::new(b))
}
pub fn cnot(a: Cond) -> Cond {
    Cond::Not(Box::new(a))
}

pub(crate) fn eval_expr(e: &Expr, vals: &[i64]) -> i64 {
    match e {
        Expr::Const(c) => *c,
        Expr::Var(i) => vals[*i],
        Expr::Add(a, b) => eval_expr(a, vals) + eval_expr(b, vals),
        Expr::Sub(a, b) => eval_expr(a, vals) - eval_expr(b, vals),
        Expr::Scale(c, a) => c * eval_expr(a, vals),
    }
}
pub(crate) fn eval_cond(c: &Cond, vals: &[i64]) -> bool {
    match c {
        Cond::Cmp(a, r, b) => {
            let (x, y) = (eval_expr(a, vals), eval_expr(b, vals));
            match r {
                Rel::Lt => x < y,
                Rel::Le => x <= y,
                Rel::Eq => x == y,
                Rel::Ne => x != y,
                Rel::Gt => x > y,
                Rel::Ge => x >= y,
            }
        }
        Cond::And(a, b) => eval_cond(a, vals) && eval_cond(b, vals),
        Cond::Or(a, b) => eval_cond(a, vals) || eval_cond(b, vals),
        Cond::Not(a) => !eval_cond(a, vals),
    }
}
pub(crate) fn eval_lin(e: &Expr, vars: &[Lin]) -> Lin {
    match e {
        Expr::Const(c) => Lin::konst(*c),
        Expr::Var(i) => vars[*i].clone(),
        Expr::Add(a, b) => eval_lin(a, vars).add(&eval_lin(b, vars), 1),
        Expr::Sub(a, b) => eval_lin(a, vars).add(&eval_lin(b, vars), -1),
        Expr::Scale(c, a) => eval_lin(a, vars).scale(*c),
    }
}
/// Condition -> formula over the current symbolic values; `pos == false` yields the negation directly (De Morgan, relation flip).
pub(crate) fn to_f(c: &Cond, vars: &[Lin], pos: bool) -> F {
    match c {
        Cond::Cmp(a, r, b) => {
            let d = eval_lin(a, vars).add(&eval_lin(b, vars), -1);
            let r = if pos {
                *r
            } else {
                match r {
                    Rel::Lt => Rel::Ge,
                    Rel::Le => Rel::Gt,
                    Rel::Eq => Rel::Ne,
                    Rel::Ne => Rel::Eq,
                    Rel::Gt => Rel::Le,
                    Rel::Ge => Rel::Lt,
                }
            };
            let one = Lin::konst(1);
            match r {
                Rel::Lt => le(d.add(&one, 1)),
                Rel::Le => le(d),
                Rel::Gt => le(d.scale(-1).add(&one, 1)),
                Rel::Ge => le(d.scale(-1)),
                Rel::Eq => eq0(&d),
                Rel::Ne => f_or(vec![le(d.add(&one, 1)), le(d.scale(-1).add(&one, 1))]),
            }
        }
        Cond::And(a, b) => {
            let (x, y) = (to_f(a, vars, pos), to_f(b, vars, pos));
            if pos {
                f_and(vec![x, y])
            } else {
                f_or(vec![x, y])
            }
        }
        Cond::Or(a, b) => {
            let (x, y) = (to_f(a, vars, pos), to_f(b, vars, pos));
            if pos {
                f_or(vec![x, y])
            } else {
                f_and(vec![x, y])
            }
        }
        Cond::Not(a) => to_f(a, vars, !pos),
    }
}

pub fn prog(name: &'static str, nloc: usize, bounds: &[(i64, i64)], body: Vec<Stmt>) -> Program {
    Program {
        name,
        nin: bounds.len(),
        nloc,
        bounds: bounds.to_vec(),
        body,
    }
}
pub fn asg(d: usize, e: Expr) -> Stmt {
    Stmt::Assign(d, e)
}
pub fn iff(c: Cond, t: Vec<Stmt>, e: Vec<Stmt>) -> Stmt {
    Stmt::If(c, t, e)
}
pub fn assert_(id: usize, c: Cond) -> Stmt {
    Stmt::Assert(id, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::eval_f;

    #[test]
    fn a_negated_condition_is_the_negated_formula() {
        let conds = [
            lt(v(0), v(1)),
            ne(add(v(0), k(1)), v(1)),
            cnot(cand(ge(v(0), k(0)), leq(v(1), mul(2, v(0))))),
        ];
        let vars = [Lin::var(0), Lin::var(1)];
        for c in &conds {
            let (pos, negd) = (to_f(c, &vars, true), to_f(c, &vars, false));
            for x in -3..=3 {
                for y in -3..=3 {
                    let truth = eval_cond(c, &[x, y]);
                    assert_eq!(eval_f(&pos, &[x, y]), truth, "{c:?} at ({x}, {y})");
                    assert_eq!(eval_f(&negd, &[x, y]), !truth, "not {c:?} at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_program_counts_its_inputs_from_the_bounds() {
        let p = prog("p", 2, &[(0, 1), (0, 1), (0, 1)], vec![]);
        assert_eq!((p.nin, p.nloc), (3, 2));
    }
}
