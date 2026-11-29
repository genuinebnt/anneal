//! Control flow that joins: `&&` and `||` (short-circuit), `if`, and blocks with their
//! `let` statements. Each branch writes the result to one shared temporary, and the
//! branches meet again in a join block.

use super::FnLower;
use crate::mir::*;
use crate::sema::hir::*;

impl FnLower<'_, '_> {
    pub(super) fn short_circuit(&mut self, op: BinOp, a: &HirExpr, b: &HirExpr) -> Operand {
        let res = self.temp(Ty::Bool);
        self.multi.insert(res);
        let av = self.expr(a);
        self.emit(StmtKind::Assign(res, Rvalue::Use(av)));
        let (rhs, join) = (self.new_block(), self.new_block());
        let (t, e) = if op == BinOp::And {
            (rhs, join)
        } else {
            (join, rhs)
        };
        self.set_term(Terminator::Branch {
            cond: Operand::Local(res),
            then_bb: t,
            else_bb: e,
        });
        self.cur = Some(rhs);
        let bv = self.expr(b);
        self.emit(StmtKind::Assign(res, Rvalue::Use(bv)));
        self.goto(join);
        self.cur = Some(join);
        Operand::Local(res)
    }

    pub(super) fn if_(
        &mut self,
        ty: &Ty,
        c: &HirExpr,
        t: &HirExpr,
        el: Option<&HirExpr>,
    ) -> Operand {
        let cond = self.expr(c);
        let (tb, eb, join) = (self.new_block(), self.new_block(), self.new_block());
        self.set_term(Terminator::Branch {
            cond,
            then_bb: tb,
            else_bb: eb,
        });
        let res = self.join_temp(ty);
        for (blk, body) in [(tb, Some(t)), (eb, el)] {
            self.cur = Some(blk);
            if let Some(body) = body {
                let v = self.expr(body);
                if let Some(r) = res {
                    self.emit(StmtKind::Assign(r, Rvalue::Use(v)));
                }
            }
            self.goto(join);
        }
        self.cur = Some(join);
        res.map_or(Operand::UNIT, Operand::Local)
    }

    pub(super) fn block(&mut self, b: &HirBlock) -> Operand {
        for s in &b.stmts {
            match s {
                HirStmt::Let { pat, init } => {
                    let v = self.expr(init);
                    if self.cur.is_none() {
                        return Operand::UNIT;
                    }
                    match &pat.kind {
                        HirPatKind::Bind(d, _) => {
                            let l = self.local_of(*d);
                            self.assign_to(l, v);
                        }
                        _ => {
                            let v = self.own_temp(v, &pat.ty);
                            let fail = self.new_block();
                            self.pat(pat, v, fail);
                        }
                    }
                }
                HirStmt::Expr(x) => {
                    self.expr(x);
                }
            }
        }
        match &b.tail {
            Some(t) => self.expr(t),
            None => Operand::UNIT,
        }
    }

    /// Copy a named local into a temporary so later reassignment cannot change it.
    pub(super) fn own_temp(&mut self, o: Operand, ty: &Ty) -> Operand {
        if self.is_named(&o) {
            let ty = self.ty(ty);
            self.rv(ty, Rvalue::Use(o))
        } else {
            o
        }
    }
}
