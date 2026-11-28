//! Pattern matching at run time: does a value fit a pattern? Bindings are written
//! into the frame's local slots as the match goes, so a guard can read them.

use super::value::Value;
use super::{Interp, R, internal};
use crate::sema::hir::*;
use crate::syntax::ast::Lit;

impl Interp<'_> {
    pub(super) fn match_pat(&mut self, p: &HirPat, v: &Value) -> R<bool> {
        match (&p.kind, v) {
            (HirPatKind::Wild, _) => Ok(true),
            (HirPatKind::Bind(d, _), _) => {
                let i = self.slot(*d)?;
                self.locals[i] = v.clone();
                Ok(true)
            }
            (HirPatKind::Lit(l), _) => Ok(match (l, v) {
                (Lit::Int(a), Value::Int(b)) => a == b,
                (Lit::Bool(a), Value::Bool(b)) => a == b,
                (Lit::Str(a), Value::Str(b)) => a.as_str() == &**b,
                (Lit::Unit, Value::Unit) => true,
                _ => false,
            }),
            (HirPatKind::Tuple(ps), Value::Tuple(vs)) => self.match_all(ps, vs),
            (HirPatKind::Struct(_, ps), Value::Adt(a)) => self.match_all(ps, &a.fields),
            (
                HirPatKind::Variant {
                    variant, fields, ..
                },
                Value::Adt(a),
            ) => {
                if a.variant != *variant {
                    return Ok(false);
                }
                self.match_all(fields, &a.fields)
            }
            (HirPatKind::Or(ps), _) => {
                for q in ps {
                    if self.match_pat(q, v)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Err(internal("pattern/value shape mismatch")),
        }
    }

    fn match_all(&mut self, ps: &[HirPat], vs: &[Value]) -> R<bool> {
        for (p, v) in ps.iter().zip(vs) {
            if !self.match_pat(p, v)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
