//! The built-in functions: `print`, `println`, `assert`, `panic`, `to_str`, `len`, `push`,
//! `pop` and `chars`.
//! Output goes to the interpreter's buffer, which `run_with` writes to the sink at the end.

use super::value::Value;
use super::{Interp, R, RuntimeErrorKind, fail, internal};
use crate::sema::hir::*;
use crate::source::Span;
use std::cell::RefCell;
use std::rc::Rc;

fn display(v: &Value) -> R<String> {
    Ok(match v {
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Str(s) => s.to_string(),
        Value::Unit => "()".to_string(),
        _ => return Err(internal("value is not printable")),
    })
}

impl Interp<'_> {
    pub(super) fn builtin(&mut self, b: Builtin, args: &[HirExpr], span: Span) -> R<Value> {
        let mut vs = Vec::with_capacity(args.len());
        for a in args {
            vs.push(self.eval(a)?);
        }
        match (b, vs.as_slice()) {
            (Builtin::Print, [v]) => {
                self.out.extend_from_slice(display(v)?.as_bytes());
                Ok(Value::Unit)
            }
            (Builtin::Println, vs) => {
                if let Some(v) = vs.first() {
                    self.out.extend_from_slice(display(v)?.as_bytes());
                }
                self.out.push(b'\n');
                Ok(Value::Unit)
            }
            (Builtin::Assert, [c, rest @ ..]) => {
                if Self::as_bool(c.clone())? {
                    return Ok(Value::Unit);
                }
                let msg = match rest.first() {
                    Some(m) => format!("assertion failed: {}", display(m)?),
                    None => "assertion failed".to_string(),
                };
                Err(fail(RuntimeErrorKind::AssertFail, msg, span))
            }
            (Builtin::Panic, [m]) => Err(fail(
                RuntimeErrorKind::Panic,
                format!("panic: {}", display(m)?),
                span,
            )),
            (Builtin::ToStr, [v]) => Ok(Value::Str(Rc::from(display(v)?.as_str()))),
            (Builtin::Len, [Value::Str(s)]) => Ok(Value::Int(s.len() as i64)),
            (Builtin::Len, [Value::Array(a)]) => Ok(Value::Int(a.borrow().len() as i64)),
            (Builtin::Push, [Value::Array(a), v]) => {
                a.borrow_mut().push(v.clone());
                Ok(Value::Unit)
            }
            (Builtin::Pop, [Value::Array(a)]) => a
                .borrow_mut()
                .pop()
                .ok_or_else(|| fail(RuntimeErrorKind::EmptyPop, "pop from an empty array", span)),
            (Builtin::Chars, [Value::Str(s)]) => {
                let cs: Vec<Value> = s
                    .chars()
                    .map(|c| Value::Str(Rc::from(c.to_string().as_str())))
                    .collect();
                Ok(Value::Array(Rc::new(RefCell::new(cs))))
            }
            _ => Err(internal("bad built-in call")),
        }
    }
}
