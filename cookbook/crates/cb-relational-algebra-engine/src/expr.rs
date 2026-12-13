//! Typed expressions: columns, literals, NOT and binary operators over Int, Bool and Str. The type checker rejects
//! `a + 'x'` and `a = 'x'` before anything runs, as a planner's binder would; the evaluator then cannot fail.

use std::collections::BTreeSet;

use crate::relation::{Schema, Type, Value, pos};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    // The language has OR and subtraction: the checker and the evaluator handle them (see the unit tests), but no
    // check builds one, so the compiler would call them dead.
    #[allow(dead_code)]
    Or,
    Add,
    #[allow(dead_code)]
    Sub,
}
#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Col(String),
    Lit(Value),
    Not(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
}
pub(crate) fn col(s: &str) -> Expr {
    Expr::Col(s.into())
}
pub(crate) fn int(i: i64) -> Expr {
    Expr::Lit(Value::Int(i))
}
pub(crate) fn text(s: &str) -> Expr {
    Expr::Lit(Value::Str(s.into()))
}
pub(crate) fn bin(op: Op, a: Expr, b: Expr) -> Expr {
    Expr::Bin(op, Box::new(a), Box::new(b))
}
pub(crate) fn and(a: Expr, b: Expr) -> Expr {
    bin(Op::And, a, b)
}

impl Expr {
    fn cols(&self, out: &mut BTreeSet<String>) {
        match self {
            Expr::Col(c) => {
                out.insert(c.clone());
            }
            Expr::Lit(_) => {}
            Expr::Not(e) => e.cols(out),
            Expr::Bin(_, a, b) => {
                a.cols(out);
                b.cols(out);
            }
        }
    }
    pub(crate) fn col_set(&self) -> BTreeSet<String> {
        let mut s = BTreeSet::new();
        self.cols(&mut s);
        s
    }
    pub(crate) fn conjuncts(self) -> Vec<Expr> {
        match self {
            Expr::Bin(Op::And, a, b) => a.conjuncts().into_iter().chain(b.conjuncts()).collect(),
            e => vec![e],
        }
    }
    pub(crate) fn typecheck(&self, schema: &Schema) -> Result<Type, String> {
        Ok(match self {
            Expr::Col(c) => schema[pos(schema, c)?].1,
            Expr::Lit(Value::Int(_)) => Type::Int,
            Expr::Lit(Value::Bool(_)) => Type::Bool,
            Expr::Lit(Value::Str(_)) => Type::Str,
            Expr::Not(e) => match e.typecheck(schema)? {
                Type::Bool => Type::Bool,
                t => return Err(format!("NOT needs Bool, got {t:?}")),
            },
            Expr::Bin(op, a, b) => {
                let (ta, tb) = (a.typecheck(schema)?, b.typecheck(schema)?);
                match op {
                    Op::And | Op::Or if ta == Type::Bool && tb == Type::Bool => Type::Bool,
                    Op::Add | Op::Sub if ta == Type::Int && tb == Type::Int => Type::Int,
                    Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge if ta == tb => Type::Bool,
                    _ => return Err(format!("operator {op:?} cannot take {ta:?} and {tb:?}")),
                }
            }
        })
    }
    pub(crate) fn eval(&self, schema: &Schema, row: &[Value]) -> Value {
        match self {
            Expr::Col(c) => row[pos(schema, c).expect("typechecked")].clone(),
            Expr::Lit(v) => v.clone(),
            Expr::Not(e) => match e.eval(schema, row) {
                Value::Bool(b) => Value::Bool(!b),
                v => panic!("NOT {v:?}"),
            },
            Expr::Bin(op, a, b) => {
                let (x, y) = (a.eval(schema, row), b.eval(schema, row));
                match (op, &x, &y) {
                    (Op::And, Value::Bool(p), Value::Bool(q)) => Value::Bool(*p && *q),
                    (Op::Or, Value::Bool(p), Value::Bool(q)) => Value::Bool(*p || *q),
                    (Op::Add, Value::Int(p), Value::Int(q)) => Value::Int(p.wrapping_add(*q)),
                    (Op::Sub, Value::Int(p), Value::Int(q)) => Value::Int(p.wrapping_sub(*q)),
                    (Op::Eq, ..) => Value::Bool(x == y),
                    (Op::Ne, ..) => Value::Bool(x != y),
                    (Op::Lt, ..) => Value::Bool(x < y),
                    (Op::Le, ..) => Value::Bool(x <= y),
                    (Op::Gt, ..) => Value::Bool(x > y),
                    (Op::Ge, ..) => Value::Bool(x >= y),
                    _ => panic!("ill-typed {op:?} {x:?} {y:?}"),
                }
            }
        }
    }
    pub(crate) fn show(&self, top: bool) -> String {
        match self {
            Expr::Col(c) => c.clone(),
            Expr::Lit(Value::Int(i)) => i.to_string(),
            Expr::Lit(Value::Bool(b)) => b.to_string(),
            Expr::Lit(Value::Str(s)) => format!("'{s}'"),
            Expr::Not(e) => format!("NOT {}", e.show(false)),
            Expr::Bin(op, a, b) => {
                let s = match op {
                    Op::Eq => "=",
                    Op::Ne => "<>",
                    Op::Lt => "<",
                    Op::Le => "<=",
                    Op::Gt => ">",
                    Op::Ge => ">=",
                    Op::And => "AND",
                    Op::Or => "OR",
                    Op::Add => "+",
                    Op::Sub => "-",
                };
                let body = format!("{} {s} {}", a.show(false), b.show(false));
                if top { body } else { format!("({body})") }
            }
        }
    }
}
pub(crate) fn conj(mut es: Vec<Expr>) -> Option<Expr> {
    let last = es.pop()?;
    Some(es.into_iter().rev().fold(last, |acc, e| and(e, acc)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        vec![("a".into(), Type::Int), ("ok".into(), Type::Bool)]
    }

    #[test]
    fn or_and_subtraction_type_check_and_evaluate() {
        let e = bin(
            Op::Or,
            col("ok"),
            bin(Op::Lt, bin(Op::Sub, col("a"), int(2)), int(0)),
        );
        assert_eq!(e.typecheck(&schema()), Ok(Type::Bool));
        let row = [Value::Int(1), Value::Bool(false)];
        assert_eq!(e.eval(&schema(), &row), Value::Bool(true), "1 - 2 < 0");
        assert!(
            bin(Op::Sub, col("ok"), int(1))
                .typecheck(&schema())
                .is_err()
        );
    }

    #[test]
    fn conjuncts_split_and_conj_rebuilds_right_nested() {
        let e = conj(vec![col("p"), col("q"), col("r")]).unwrap();
        assert_eq!(e.show(true), "p AND (q AND r)");
        assert_eq!(e.conjuncts().len(), 3);
        assert!(conj(vec![]).is_none());
    }
}
