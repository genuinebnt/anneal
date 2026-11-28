//! Pattern matching. `pat` tests one pattern against a value: on success control
//! continues with the bindings assigned, on failure it jumps to `fail`. `match_` chains the
//! arms, using a `Switch` on the variant tag when the scrutinee's patterns allow it.

use super::{Cx, FnLower};
use crate::mir::*;
use crate::sema::hir::*;
use crate::syntax::ast::Lit;

impl FnLower<'_, '_> {
    /// Test pattern `p` against `v`: on success control continues in the
    /// current block with bindings assigned, on failure it jumps to `fail`.
    pub(super) fn pat(&mut self, p: &HirPat, v: Operand, fail: BlockId) {
        if self.cur.is_none() {
            return;
        }
        match &p.kind {
            HirPatKind::Wild | HirPatKind::Error => {}
            HirPatKind::Bind(d, _) => {
                let l = self.local_of(*d);
                self.emit(StmtKind::Assign(l, Rvalue::Use(v)));
            }
            HirPatKind::Lit(l) => {
                let c = Operand::Const(match l {
                    Lit::Int(i) => Const::Int(*i),
                    Lit::Bool(b) => Const::Bool(*b),
                    Lit::Str(s) => Const::Str(Rc::from(s.as_str())),
                    Lit::Unit => Const::Unit,
                });
                if matches!(l, Lit::Unit) {
                    return;
                }
                let eq = self.rv(Ty::Bool, Rvalue::Binary(BinOp::Eq, v, c));
                self.branch_to(eq, fail);
            }
            HirPatKind::Tuple(ps) | HirPatKind::Struct(_, ps) => self.pat_fields(ps, &v, fail),
            HirPatKind::Variant {
                enum_def,
                variant,
                fields,
            } => {
                if self
                    .cx
                    .prog
                    .enum_info(*enum_def)
                    .is_some_and(|e| e.variants.len() > 1)
                {
                    let tag = self.rv(Ty::Int, Rvalue::Tag(v.clone()));
                    let eq = self.rv(
                        Ty::Bool,
                        Rvalue::Binary(BinOp::Eq, tag, Operand::int(*variant as i64)),
                    );
                    self.branch_to(eq, fail);
                }
                self.pat_fields(fields, &v, fail);
            }
            HirPatKind::Or(alts) => {
                let ok = self.new_block();
                for (i, a) in alts.iter().enumerate() {
                    if i + 1 == alts.len() {
                        self.pat(a, v.clone(), fail);
                    } else {
                        let next = self.new_block();
                        self.pat(a, v.clone(), next);
                        self.goto(ok);
                        self.cur = Some(next);
                    }
                }
                self.goto(ok);
                self.cur = Some(ok);
            }
        }
    }

    fn pat_fields(&mut self, ps: &[HirPat], v: &Operand, fail: BlockId) {
        for (i, q) in ps.iter().enumerate() {
            if matches!(q.kind, HirPatKind::Wild) {
                continue;
            }
            let ty = self.ty(&q.ty);
            let f = self.rv(ty, Rvalue::Field(v.clone(), i as u32));
            self.pat(q, f, fail);
        }
    }

    /// Continue when `cond` is true, jump to `fail` otherwise.
    fn branch_to(&mut self, cond: Operand, fail: BlockId) {
        let ok = self.new_block();
        self.set_term(Terminator::Branch {
            cond,
            then_bb: ok,
            else_bb: fail,
        });
        self.cur = Some(ok);
    }

    /// Arms are tried in order; for enum scrutinees a `Switch` on the tag
    /// jumps straight to the first arm that can match each variant.
    pub(super) fn match_(&mut self, ty: &Ty, s: &HirExpr, arms: &[HirArm]) -> Operand {
        let sv = self.expr(s);
        let sv = self.own_temp(sv, &s.ty);
        if self.cur.is_none() {
            return Operand::UNIT;
        }
        let res = self.join_temp(ty);
        let join = self.new_block();
        let n = arms.len();
        let entries: Vec<BlockId> = (0..=n).map(|_| self.new_block()).collect(); // entries[n]: no arm matched
        let multi_variant = |p: &HirPat, cx: &Cx| match &p.kind {
            HirPatKind::Variant { enum_def, .. } => cx
                .prog
                .enum_info(*enum_def)
                .is_some_and(|e| e.variants.len() > 1),
            _ => false,
        };
        let tag_ok: Vec<Option<BlockId>> = arms
            .iter()
            .map(|a| {
                if multi_variant(&a.pat, self.cx) {
                    Some(self.new_block())
                } else {
                    None
                }
            })
            .collect();
        // Dispatch.
        if let Ty::Adt(def, _, _) = self.ty(&s.ty)
            && let Some(en) = self.cx.prog.enum_info(def)
            && n >= 2
            && en.variants.len() >= 2
        {
            let tag = self.rv(Ty::Int, Rvalue::Tag(sv.clone()));
            let cases = (0..en.variants.len())
                .map(|v| {
                    let target = arms
                        .iter()
                        .enumerate()
                        .find_map(|(i, a)| match &a.pat.kind {
                            HirPatKind::Variant { variant, .. } if *variant == v => {
                                Some(tag_ok[i].unwrap_or(entries[i]))
                            }
                            HirPatKind::Variant { .. } => None,
                            _ => Some(entries[i]),
                        })
                        .unwrap_or(entries[n]);
                    (v as i64, target)
                })
                .collect();
            self.set_term(Terminator::Switch {
                value: tag,
                cases,
                default: entries[n],
            });
        } else {
            self.goto(entries[0]);
        }
        for (i, arm) in arms.iter().enumerate() {
            self.cur = Some(entries[i]);
            let fail = entries[i + 1];
            match (&arm.pat.kind, tag_ok[i]) {
                (
                    HirPatKind::Variant {
                        variant, fields, ..
                    },
                    Some(ok),
                ) => {
                    let tag = self.rv(Ty::Int, Rvalue::Tag(sv.clone()));
                    let eq = self.rv(
                        Ty::Bool,
                        Rvalue::Binary(BinOp::Eq, tag, Operand::int(*variant as i64)),
                    );
                    self.set_term(Terminator::Branch {
                        cond: eq,
                        then_bb: ok,
                        else_bb: fail,
                    });
                    self.cur = Some(ok);
                    self.pat_fields(fields, &sv, fail);
                }
                _ => self.pat(&arm.pat, sv.clone(), fail),
            }
            if let Some(g) = &arm.guard {
                let c = self.expr(g);
                self.branch_to(c, fail);
            }
            let v = self.expr(&arm.body);
            if let Some(r) = res {
                self.emit(StmtKind::Assign(r, Rvalue::Use(v)));
            }
            self.goto(join);
        }
        self.cur = Some(entries[n]);
        self.set_term(Terminator::Unreachable);
        self.cur = Some(join);
        res.map_or(Operand::UNIT, Operand::Local)
    }
}
