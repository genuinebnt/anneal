//! Runtime values and the operators on them.
//!
//! Arrays are shared references (`Rc<RefCell<..>>`), so aliasing is visible. Tuples and
//! enums or structs (`Adt`) are values: they sit behind an `Rc` and are copied on write.
//! `binop` is where integer arithmetic traps: overflow, division by zero and `i64::MIN / -1`
//! are runtime errors, never wrapped results.

use super::{R, RuntimeErrorKind, fail, internal};
use crate::sema::types::DefId;
use crate::source::Span;
use crate::syntax::ast::BinOp;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(super) struct AdtVal {
    pub(super) def: DefId,
    pub(super) variant: usize,
    pub(super) fields: Vec<Value>,
}

#[derive(Clone, Debug)]
pub(super) enum Value {
    Int(i64),
    Bool(bool),
    Str(Rc<str>),
    Unit,
    Tuple(Rc<Vec<Value>>),
    Array(Rc<RefCell<Vec<Value>>>),
    Adt(Rc<AdtVal>),
    Fn(DefId),
}

fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Unit, Value::Unit) => true,
        (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| values_eq(p, q))
        }
        (Value::Array(x), Value::Array(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| values_eq(p, q))
        }
        (Value::Adt(x), Value::Adt(y)) => {
            x.def == y.def
                && x.variant == y.variant
                && x.fields
                    .iter()
                    .zip(y.fields.iter())
                    .all(|(p, q)| values_eq(p, q))
        }
        (Value::Fn(x), Value::Fn(y)) => x == y,
        _ => false,
    }
}

pub(super) fn binop(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
    use RuntimeErrorKind::*;
    match (op, &l, &r) {
        (BinOp::Eq, ..) => Ok(Value::Bool(values_eq(&l, &r))),
        (BinOp::Ne, ..) => Ok(Value::Bool(!values_eq(&l, &r))),
        (BinOp::Add, Value::Str(a), Value::Str(b)) => {
            Ok(Value::Str(Rc::from(format!("{a}{b}").as_str())))
        }
        (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, Value::Str(a), Value::Str(b)) => {
            Ok(Value::Bool(cmp(op, a.cmp(b))))
        }
        (_, Value::Int(a), Value::Int(b)) => {
            let (a, b) = (*a, *b);
            let ovf = |what: &str| fail(Overflow, format!("integer overflow in {what}"), span);
            match op {
                BinOp::Add => a
                    .checked_add(b)
                    .map(Value::Int)
                    .ok_or_else(|| ovf("addition")),
                BinOp::Sub => a
                    .checked_sub(b)
                    .map(Value::Int)
                    .ok_or_else(|| ovf("subtraction")),
                BinOp::Mul => a
                    .checked_mul(b)
                    .map(Value::Int)
                    .ok_or_else(|| ovf("multiplication")),
                BinOp::Div | BinOp::Rem => {
                    if b == 0 {
                        return Err(fail(
                            DivZero,
                            if op == BinOp::Div {
                                "division by zero"
                            } else {
                                "remainder by zero"
                            },
                            span,
                        ));
                    }
                    let r = if op == BinOp::Div {
                        a.checked_div(b)
                    } else {
                        a.checked_rem(b)
                    };
                    r.map(Value::Int).ok_or_else(|| ovf("division"))
                }
                _ => Ok(Value::Bool(cmp(op, a.cmp(&b)))),
            }
        }
        _ => Err(internal("bad operands")),
    }
}

fn cmp(op: BinOp, o: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match op {
        BinOp::Lt => o == Less,
        BinOp::Le => o != Greater,
        BinOp::Gt => o == Greater,
        _ => o != Less,
    }
}
