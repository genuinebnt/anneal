//! Places and assignment. A place (`x`, `p.f`, `a[i]`) is lowered once to a `Place`
//! path, then read and written through it, so `a[i] += 1` evaluates `a` and `i` only once.
//! Aggregates are values: storing into `p.q.x` reads `p.q`, updates the copy and writes it back.

use super::FnLower;
use crate::mir::*;
use crate::sema::hir::*;

enum Place {
    Local(LocalId),
    Field(Box<Place>, u32, Ty),
    Index(Operand, Operand, Ty, Span),
}

impl FnLower<'_, '_> {
    pub(super) fn assign(&mut self, op: Option<BinOp>, target: &HirExpr, value: &HirExpr) {
        let rhs = self.expr(value);
        if self.cur.is_none() {
            return;
        }
        if let HirExprKind::Local(d) = &target.kind {
            let l = self.local_of(*d);
            match op {
                None => self.assign_to(l, rhs),
                Some(o) => self.emit(StmtKind::Assign(
                    l,
                    Rvalue::Binary(o, Operand::Local(l), rhs),
                )),
            }
            return;
        }
        let place = self.place(target);
        let new = match op {
            None => rhs,
            Some(o) => {
                let cur = self.read_place(&place);
                let ty = self.ty(&target.ty);
                self.rv(ty, Rvalue::Binary(o, cur, rhs))
            }
        };
        self.write_place(&place, new);
    }

    fn place(&mut self, t: &HirExpr) -> Place {
        match &t.kind {
            HirExprKind::Local(d) => Place::Local(self.local_of(*d)),
            HirExprKind::Field(b, i) | HirExprKind::TupleField(b, i) => {
                let inner = self.place(b);
                Place::Field(Box::new(inner), *i as u32, self.ty(&t.ty))
            }
            HirExprKind::Index(b, i) => {
                let v = self.ordered(&[b, i]);
                let [a, ix]: [Operand; 2] = v.try_into().expect("two operands");
                Place::Index(a, ix, self.ty(&t.ty), t.span)
            }
            _ => {
                self.cx
                    .err
                    .get_or_insert("assignment to a non-place".into());
                Place::Local(0)
            }
        }
    }

    fn read_place(&mut self, p: &Place) -> Operand {
        match p {
            Place::Local(l) => Operand::Local(*l),
            Place::Field(inner, i, ty) => {
                let b = self.read_place(inner);
                self.rv(ty.clone(), Rvalue::Field(b, *i))
            }
            Place::Index(a, i, ty, sp) => {
                let saved = std::mem::replace(&mut self.span, *sp);
                let r = self.rv(ty.clone(), Rvalue::Index(a.clone(), i.clone(), true));
                self.span = saved;
                r
            }
        }
    }

    /// Store into a place. Aggregates have value semantics, so a nested field
    /// store reads the parent, updates the copy (copy-on-write) and writes it back.
    fn write_place(&mut self, p: &Place, v: Operand) {
        match p {
            Place::Local(l) => self.assign_to(*l, v),
            Place::Index(a, i, _, sp) => {
                let saved = std::mem::replace(&mut self.span, *sp);
                self.emit(StmtKind::SetIndex(a.clone(), i.clone(), v, true));
                self.span = saved;
            }
            Place::Field(inner, i, _) => {
                let base = self.read_place(inner);
                if let Operand::Local(l) = base {
                    self.emit(StmtKind::SetField(l, *i, v));
                    if !matches!(**inner, Place::Local(_)) {
                        self.write_place(inner, base);
                    }
                }
            }
        }
    }
}
