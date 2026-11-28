//! Expressions: literals, columns, comparisons, arithmetic, AND, OR and IN, with the helpers that take them apart
//! (conjuncts, the tables an expression touches) and evaluation over a row. NULL makes every comparison false.

use crate::catalog::ColRef;
use crate::util::{NULL, truthy};

/// A comparison or an arithmetic operator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Mul,
}

/// An expression over the columns of a row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Expr {
    Lit(i64),
    Col(ColRef),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    In(Box<Expr>, Vec<i64>),
}
use Expr::*;

/// The column `c` of table `t`.
pub fn col(t: usize, c: usize) -> Expr {
    Col(ColRef { t, c })
}
/// `a op b`.
pub fn bin(op: BinOp, a: Expr, b: Expr) -> Expr {
    Bin(op, Box::new(a), Box::new(b))
}
/// `a AND b`.
pub fn and2(a: Expr, b: Expr) -> Expr {
    And(Box::new(a), Box::new(b))
}
/// `a OR b`.
pub fn or2(a: Expr, b: Expr) -> Expr {
    Or(Box::new(a), Box::new(b))
}
fn flatten_and(e: &Expr, out: &mut Vec<Expr>) {
    if let And(a, b) = e {
        flatten_and(a, out);
        flatten_and(b, out);
    } else {
        out.push(e.clone());
    }
}
pub(crate) fn conjuncts(e: &Expr) -> Vec<Expr> {
    let mut v = Vec::new();
    flatten_and(e, &mut v);
    v
}
pub(crate) fn and_all(v: &[Expr]) -> Expr {
    v.iter().cloned().reduce(and2).unwrap_or(Lit(1))
}
fn refs(e: &Expr, out: &mut Vec<ColRef>) {
    match e {
        Lit(_) => {}
        Col(c) => out.push(*c),
        Bin(_, a, b) | And(a, b) | Or(a, b) => {
            refs(a, out);
            refs(b, out);
        }
        In(x, _) => refs(x, out),
    }
}
pub(crate) fn col_refs(e: &Expr) -> Vec<ColRef> {
    let mut v = Vec::new();
    refs(e, &mut v);
    v
}
/// Bitmask of table ids an expression touches.
pub(crate) fn etables(e: &Expr) -> u32 {
    col_refs(e).iter().fold(0, |m, c| m | 1 << c.t)
}

pub(crate) fn eval(e: &Expr, row: &[i64], schema: &[ColRef]) -> i64 {
    match e {
        Lit(v) => *v,
        Col(c) => {
            row[schema
                .iter()
                .position(|s| s == c)
                .expect("column in schema")]
        }
        Bin(op, a, b) => {
            let (x, y) = (eval(a, row, schema), eval(b, row, schema));
            match op {
                // NULL in, NULL out. An overflow also gives NULL (so does a result equal to the sentinel itself).
                BinOp::Add | BinOp::Mul if x == NULL || y == NULL => NULL,
                BinOp::Add => x.checked_add(y).unwrap_or(NULL),
                BinOp::Mul => x.checked_mul(y).unwrap_or(NULL),
                _ if x == NULL || y == NULL => 0,
                BinOp::Eq => (x == y) as i64,
                BinOp::Ne => (x != y) as i64,
                BinOp::Lt => (x < y) as i64,
                BinOp::Le => (x <= y) as i64,
                BinOp::Gt => (x > y) as i64,
                BinOp::Ge => (x >= y) as i64,
            }
        }
        And(a, b) => (truthy(eval(a, row, schema)) && truthy(eval(b, row, schema))) as i64,
        Or(a, b) => (truthy(eval(a, row, schema)) || truthy(eval(b, row, schema))) as i64,
        In(x, vs) => {
            let v = eval(x, row, schema);
            (v != NULL && vs.contains(&v)) as i64
        }
    }
}

fn flip(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        o => o,
    }
}
/// Normalise `col op lit` / `lit op col` into (col, op, lit).
pub(crate) fn col_lit(e: &Expr) -> Option<(ColRef, BinOp, i64)> {
    match e {
        Bin(op, a, b) => match (&**a, &**b) {
            (Col(c), Lit(v)) => Some((*c, *op, *v)),
            (Lit(v), Col(c)) => Some((*c, flip(*op), *v)),
            _ => None,
        },
        _ => None,
    }
}
