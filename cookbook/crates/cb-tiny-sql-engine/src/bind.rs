//! Binding and evaluation. `bind` turns column names into indices and checks types statically, so a type error
//! surfaces before any row is read. `apply` and `eval` follow SQL's three-valued logic: NULL in, NULL out, except
//! that `NULL AND false` is false and `NULL OR true` is true.

use crate::ast::{BinOp, Expr};
use crate::value::{Res, SqlError, Ty, Value, overflow, type_err};

type Schema = [(String, Ty)];

#[derive(Debug, Clone)]
pub(crate) enum Bound {
    Lit(Value),
    Col(usize),
    Not(Box<Bound>),
    Neg(Box<Bound>),
    IsNull(Box<Bound>, bool),
    Bin(BinOp, Box<Bound>, Box<Bound>),
}

pub(crate) fn col_index(schema: &Schema, name: &str) -> Res<usize> {
    schema
        .iter()
        .position(|(n, _)| n == name)
        .ok_or_else(|| SqlError::Catalog(format!("unknown column `{name}`")))
}

/// `None` as a type means "the NULL literal": it is compatible with everything.
pub(crate) fn expect_ty(got: Option<Ty>, want: Ty, ctx: &str) -> Res<()> {
    match got {
        None => Ok(()),
        Some(t) if t == want => Ok(()),
        Some(t) => type_err(format!("{ctx} must be {want:?}, found {t:?}")),
    }
}

pub(crate) fn bind(e: &Expr, schema: &Schema) -> Res<(Bound, Option<Ty>)> {
    Ok(match e {
        Expr::Lit(v) => (Bound::Lit(v.clone()), v.ty()),
        Expr::Col(c) => {
            let i = col_index(schema, c)?;
            (Bound::Col(i), Some(schema[i].1))
        }
        Expr::Not(x) => {
            let (b, t) = bind(x, schema)?;
            expect_ty(t, Ty::Bool, "operand of NOT")?;
            (Bound::Not(b.into()), Some(Ty::Bool))
        }
        Expr::Neg(x) => {
            let (b, t) = bind(x, schema)?;
            expect_ty(t, Ty::Int, "operand of unary -")?;
            (Bound::Neg(b.into()), Some(Ty::Int))
        }
        Expr::IsNull(x, neg) => (
            Bound::IsNull(bind(x, schema)?.0.into(), *neg),
            Some(Ty::Bool),
        ),
        Expr::Bin(op, l, r) => {
            let ((lb, lt), (rb, rt)) = (bind(l, schema)?, bind(r, schema)?);
            let out = match op {
                BinOp::And | BinOp::Or => {
                    expect_ty(lt, Ty::Bool, "left operand of AND/OR")?;
                    expect_ty(rt, Ty::Bool, "right operand of AND/OR")?;
                    Ty::Bool
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                    expect_ty(lt, Ty::Int, "left operand of arithmetic")?;
                    expect_ty(rt, Ty::Int, "right operand of arithmetic")?;
                    Ty::Int
                }
                _ => {
                    if let (Some(a), Some(b)) = (lt, rt)
                        && a != b
                    {
                        return type_err(format!("cannot compare {a:?} with {b:?}"));
                    }
                    Ty::Bool
                }
            };
            (Bound::Bin(*op, lb.into(), rb.into()), Some(out))
        }
    })
}

fn tri(v: &Value) -> Option<bool> {
    if let Value::Bool(b) = v {
        Some(*b)
    } else {
        None
    }
}
fn from_tri(b: Option<bool>) -> Value {
    b.map_or(Value::Null, Value::Bool)
}

fn apply(op: BinOp, l: Value, r: Value) -> Res<Value> {
    // AND/OR must see NULL operands, so they are handled before the generic "NULL in, NULL out" rule.
    match op {
        BinOp::And => {
            return Ok(from_tri(match (tri(&l), tri(&r)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            }));
        }
        BinOp::Or => {
            return Ok(from_tri(match (tri(&l), tri(&r)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            }));
        }
        _ => {}
    }
    if l == Value::Null || r == Value::Null {
        return Ok(Value::Null);
    }
    if let (Value::Int(a), Value::Int(b)) = (&l, &r) {
        let (a, b) = (*a, *b);
        let arith = match op {
            BinOp::Add => Some(a.checked_add(b)),
            BinOp::Sub => Some(a.checked_sub(b)),
            BinOp::Mul => Some(a.checked_mul(b)),
            BinOp::Div if b == 0 => return Err(SqlError::Runtime("division by zero".into())),
            BinOp::Div => Some(a.checked_div(b)),
            _ => None,
        };
        if let Some(v) = arith {
            return v.map(Value::Int).ok_or_else(overflow);
        }
    }
    if l.ty() != r.ty() {
        return type_err("operands have different types"); // unreachable after binding; kept as a value, not a panic
    }
    let o = l.cmp(&r);
    Ok(Value::Bool(match op {
        BinOp::Eq => o.is_eq(),
        BinOp::Ne => o.is_ne(),
        BinOp::Lt => o.is_lt(),
        BinOp::Le => o.is_le(),
        BinOp::Gt => o.is_gt(),
        BinOp::Ge => o.is_ge(),
        _ => return type_err("arithmetic on non-integers"),
    }))
}

pub(crate) fn eval(b: &Bound, row: &[Value]) -> Res<Value> {
    Ok(match b {
        Bound::Lit(v) => v.clone(),
        Bound::Col(i) => row
            .get(*i)
            .cloned()
            .ok_or_else(|| SqlError::Runtime("column index out of range".into()))?,
        Bound::Not(x) => from_tri(tri(&eval(x, row)?).map(|v| !v)),
        Bound::Neg(x) => match eval(x, row)? {
            Value::Int(i) => Value::Int(i.checked_neg().ok_or_else(overflow)?),
            _ => Value::Null,
        },
        Bound::IsNull(x, neg) => Value::Bool((eval(x, row)? == Value::Null) != *neg),
        Bound::Bin(op, l, r) => apply(*op, eval(l, row)?, eval(r, row)?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn and_and_or_follow_three_valued_logic() {
        let (t, f, n) = (Value::Bool(true), Value::Bool(false), Value::Null);
        let and = |a: &Value, b: &Value| apply(BinOp::And, a.clone(), b.clone()).unwrap();
        let or = |a: &Value, b: &Value| apply(BinOp::Or, a.clone(), b.clone()).unwrap();
        assert_eq!(and(&n, &f), f);
        assert_eq!(and(&n, &t), n);
        assert_eq!(or(&n, &t), t);
        assert_eq!(or(&n, &f), n);
        assert_eq!(
            apply(BinOp::Eq, n.clone(), n.clone()).unwrap(),
            n,
            "NULL = NULL is NULL"
        );
    }

    #[test]
    fn binding_resolves_columns_and_checks_types_before_any_row() {
        let schema = [("a".to_string(), Ty::Int), ("s".to_string(), Ty::Text)];
        let (b, ty) = bind(&Expr::Col("s".into()), &schema).unwrap();
        assert!(matches!(b, Bound::Col(1)));
        assert_eq!(ty, Some(Ty::Text));
        let bad = Expr::Bin(
            BinOp::Add,
            Box::new(Expr::Col("s".into())),
            Box::new(Expr::Col("a".into())),
        );
        assert!(matches!(bind(&bad, &schema), Err(SqlError::Type(_))));
        assert!(matches!(
            bind(&Expr::Col("zz".into()), &schema),
            Err(SqlError::Catalog(_))
        ));
    }

    #[test]
    fn arithmetic_errors_are_values() {
        assert_eq!(
            apply(BinOp::Div, Value::Int(1), Value::Int(0)),
            Err(SqlError::Runtime("division by zero".into()))
        );
        assert_eq!(
            apply(BinOp::Div, Value::Int(i64::MIN), Value::Int(-1)),
            Err(overflow())
        );
        let neg = Bound::Neg(Box::new(Bound::Col(0)));
        assert_eq!(eval(&neg, &[Value::Int(i64::MIN)]), Err(overflow()));
    }
}
