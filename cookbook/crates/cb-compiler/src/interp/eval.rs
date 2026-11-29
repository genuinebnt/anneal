//! `eval`: one HIR expression to one value. Every step burns fuel, so a runaway loop
//! ends in an error. `break`, `continue` and `return` travel up as `Flow` values in the
//! `Err` side of `R`, and the loop or call that owns them catches them.
//!
//! `modify` updates a place (`x`, `p.f`, `a[i]`) in place, copying a shared tuple or
//! struct first (`Rc::make_mut`).

use super::value::{AdtVal, Value, binop};
use super::{Flow, Interp, R, RuntimeErrorKind, bounds, fail, internal};
use crate::sema::hir::*;
use crate::syntax::ast::{BinOp, Lit, UnOp};
use std::cell::RefCell;
use std::rc::Rc;

impl Interp<'_> {
    pub(super) fn eval(&mut self, e: &HirExpr) -> R<Value> {
        if self.fuel == 0 {
            return Err(fail(
                RuntimeErrorKind::FuelExhausted,
                "step limit exceeded (possible infinite loop)",
                e.span,
            ));
        }
        self.fuel -= 1;
        match &e.kind {
            HirExprKind::Lit(l) => Ok(match l {
                Lit::Int(i) => Value::Int(*i),
                Lit::Bool(b) => Value::Bool(*b),
                Lit::Str(s) => Value::Str(Rc::from(s.as_str())),
                Lit::Unit => Value::Unit,
            }),
            HirExprKind::Local(d) => {
                let i = self.slot(*d)?;
                Ok(self.locals[i].clone())
            }
            HirExprKind::Fn(d, _) => Ok(Value::Fn(*d)),
            HirExprKind::Const(d) => self.eval_const(*d),
            HirExprKind::Unary(op, a) => {
                let v = self.eval(a)?;
                match op {
                    UnOp::Neg => Self::as_int(v)?
                        .checked_neg()
                        .map(Value::Int)
                        .ok_or_else(|| {
                            fail(
                                RuntimeErrorKind::Overflow,
                                "integer overflow in negation",
                                e.span,
                            )
                        }),
                    UnOp::Not => Ok(Value::Bool(!Self::as_bool(v)?)),
                }
            }
            HirExprKind::Binary(op, a, b) => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let l = Self::as_bool(self.eval(a)?)?;
                    if (*op == BinOp::And && !l) || (*op == BinOp::Or && l) {
                        return Ok(Value::Bool(l));
                    }
                    return Ok(Value::Bool(Self::as_bool(self.eval(b)?)?));
                }
                let l = self.eval(a)?;
                let r = self.eval(b)?;
                binop(*op, l, r, e.span)
            }
            HirExprKind::Assign { op, target, value } => {
                let rhs = self.eval(value)?;
                let span = e.span;
                let op = *op;
                self.modify(target, &mut |slot| {
                    let new = match op {
                        None => rhs.clone(),
                        Some(o) => binop(o, slot.clone(), rhs.clone(), span)?,
                    };
                    *slot = new;
                    Ok(())
                })?;
                Ok(Value::Unit)
            }
            HirExprKind::Call(c, args) => {
                let f = self.eval(c)?;
                let mut vs = Vec::with_capacity(args.len());
                for a in args {
                    vs.push(self.eval(a)?);
                }
                match f {
                    Value::Fn(d) => self.call_fn(d, vs, e.span),
                    _ => Err(internal("call of a non-function")),
                }
            }
            HirExprKind::Builtin(b, args) => self.builtin(*b, args, e.span),
            HirExprKind::Field(b, i) => match self.eval(b)? {
                Value::Adt(a) => a
                    .fields
                    .get(*i)
                    .cloned()
                    .ok_or_else(|| internal("field index")),
                _ => Err(internal("field of non-struct")),
            },
            HirExprKind::TupleField(b, i) => match self.eval(b)? {
                Value::Tuple(t) => t.get(*i).cloned().ok_or_else(|| internal("tuple index")),
                _ => Err(internal("tuple field of non-tuple")),
            },
            HirExprKind::Index(b, i) => {
                let arr = self.eval(b)?;
                let idx = Self::as_int(self.eval(i)?)?;
                match arr {
                    Value::Array(a) => {
                        let a = a.borrow();
                        usize::try_from(idx)
                            .ok()
                            .and_then(|u| a.get(u).cloned())
                            .ok_or_else(|| bounds(idx, a.len(), e.span))
                    }
                    _ => Err(internal("index of non-array")),
                }
            }
            HirExprKind::Struct { def, fields } => {
                let n = self
                    .prog
                    .struct_info(*def)
                    .map(|s| s.fields.len())
                    .unwrap_or(0);
                let vals = self.eval_fields(n, fields)?;
                Ok(Value::Adt(Rc::new(AdtVal {
                    def: *def,
                    variant: 0,
                    fields: vals,
                })))
            }
            HirExprKind::Variant {
                enum_def,
                variant,
                fields,
            } => {
                let n = self
                    .prog
                    .enum_info(*enum_def)
                    .map(|s| s.variants[*variant].fields.len())
                    .unwrap_or(0);
                let vals = self.eval_fields(n, fields)?;
                Ok(Value::Adt(Rc::new(AdtVal {
                    def: *enum_def,
                    variant: *variant,
                    fields: vals,
                })))
            }
            HirExprKind::Tuple(xs) => {
                let mut vs = Vec::new();
                for x in xs {
                    vs.push(self.eval(x)?);
                }
                Ok(Value::Tuple(Rc::new(vs)))
            }
            HirExprKind::Array(xs) => {
                let mut vs = Vec::new();
                for x in xs {
                    vs.push(self.eval(x)?);
                }
                Ok(Value::Array(Rc::new(RefCell::new(vs))))
            }
            HirExprKind::If(c, t, el) => {
                if Self::as_bool(self.eval(c)?)? {
                    self.eval(t)
                } else if let Some(el) = el {
                    self.eval(el)
                } else {
                    Ok(Value::Unit)
                }
            }
            HirExprKind::Match(s, arms) => {
                let v = self.eval(s)?;
                for arm in arms {
                    if self.match_pat(&arm.pat, &v)? {
                        if let Some(g) = &arm.guard
                            && !Self::as_bool(self.eval(g)?)?
                        {
                            continue;
                        }
                        return self.eval(&arm.body);
                    }
                }
                Err(fail(
                    RuntimeErrorKind::Internal,
                    "internal error: no match arm matched",
                    e.span,
                ))
            }
            HirExprKind::Block(b) => {
                for s in &b.stmts {
                    match s {
                        HirStmt::Let { pat, init } => {
                            let v = self.eval(init)?;
                            if !self.match_pat(pat, &v)? {
                                return Err(internal("refutable let"));
                            }
                        }
                        HirStmt::Expr(x) => {
                            self.eval(x)?;
                        }
                    }
                }
                match &b.tail {
                    Some(t) => self.eval(t),
                    None => Ok(Value::Unit),
                }
            }
            HirExprKind::While(c, body) => {
                while Self::as_bool(self.eval(c)?)? {
                    match self.eval(body) {
                        Ok(_) | Err(Flow::Continue) => {}
                        Err(Flow::Break(_)) => break,
                        Err(e) => return Err(e),
                    }
                }
                Ok(Value::Unit)
            }
            HirExprKind::Loop(body) => loop {
                match self.eval(body) {
                    Ok(_) | Err(Flow::Continue) => {}
                    Err(Flow::Break(v)) => return Ok(v.unwrap_or(Value::Unit)),
                    Err(e) => return Err(e),
                }
            },
            HirExprKind::Break(v) => {
                let v = match v {
                    Some(x) => Some(self.eval(x)?),
                    None => None,
                };
                Err(Flow::Break(v))
            }
            HirExprKind::Continue => Err(Flow::Continue),
            HirExprKind::Return(v) => {
                let v = match v {
                    Some(x) => self.eval(x)?,
                    None => Value::Unit,
                };
                Err(Flow::Return(v))
            }
            HirExprKind::Cast(a) => Ok(Value::Int(i64::from(Self::as_bool(self.eval(a)?)?))),
            HirExprKind::Error => Err(internal("program contains errors")),
        }
    }

    fn eval_fields(&mut self, n: usize, fields: &[(usize, HirExpr)]) -> R<Vec<Value>> {
        let mut vals = vec![Value::Unit; n];
        for (i, f) in fields {
            let v = self.eval(f)?;
            *vals.get_mut(*i).ok_or_else(|| internal("field index"))? = v;
        }
        Ok(vals)
    }

    /// Apply `f` to the storage slot designated by a place expression, evaluating
    /// index sub-expressions exactly once.
    fn modify(&mut self, target: &HirExpr, f: &mut dyn FnMut(&mut Value) -> R<()>) -> R<()> {
        match &target.kind {
            HirExprKind::Local(d) => {
                let i = self.slot(*d)?;
                f(&mut self.locals[i])
            }
            HirExprKind::Field(b, i) | HirExprKind::TupleField(b, i) => {
                let i = *i;
                self.modify(b, &mut |v| match v {
                    Value::Adt(rc) => f(Rc::make_mut(rc)
                        .fields
                        .get_mut(i)
                        .ok_or_else(|| internal("field index"))?),
                    Value::Tuple(rc) => f(Rc::make_mut(rc)
                        .get_mut(i)
                        .ok_or_else(|| internal("tuple index"))?),
                    _ => Err(internal("field of non-aggregate")),
                })
            }
            HirExprKind::Index(b, ix) => {
                let arr = self.eval(b)?;
                let idx = Self::as_int(self.eval(ix)?)?;
                match arr {
                    Value::Array(a) => {
                        let mut a = a.borrow_mut();
                        let len = a.len();
                        let slot = usize::try_from(idx)
                            .ok()
                            .and_then(|u| a.get_mut(u))
                            .ok_or_else(|| bounds(idx, len, target.span))?;
                        f(slot)
                    }
                    _ => Err(internal("index of non-array")),
                }
            }
            _ => Err(internal("not a place")),
        }
    }
}
