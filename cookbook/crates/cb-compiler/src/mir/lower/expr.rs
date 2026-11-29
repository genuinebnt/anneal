//! Expressions: `expr` lowers one HIR expression to an operand at the current point,
//! emitting the statements and blocks it needs. Calls end the current block (a `Call`
//! terminator) and continue in a fresh block. After a call that returns `!`, the current
//! point is unreachable. Built-in functions (`len`, `panic`, ...) become `Rvalue`s, not calls;
//! `panic` ends the block.

use super::{FnLower, LoopCtx};
use crate::mir::*;
use crate::sema::hir::*;
use crate::syntax::ast::Lit;

impl FnLower<'_, '_> {
    pub(super) fn expr(&mut self, e: &HirExpr) -> Operand {
        let saved = std::mem::replace(&mut self.span, e.span);
        let r = self.expr_inner(e);
        self.span = saved;
        r
    }

    fn expr_inner(&mut self, e: &HirExpr) -> Operand {
        if self.cur.is_none() {
            return Operand::UNIT;
        }
        let ty = self.ty(&e.ty);
        match &e.kind {
            HirExprKind::Lit(l) => Operand::Const(match l {
                Lit::Int(i) => Const::Int(*i),
                Lit::Bool(b) => Const::Bool(*b),
                Lit::Str(s) => Const::Str(Rc::from(s.as_str())),
                Lit::Unit => Const::Unit,
            }),
            HirExprKind::Local(d) => Operand::Local(self.local_of(*d)),
            HirExprKind::Fn(d, targs) => {
                let targs = targs.iter().map(|t| self.ty(t)).collect();
                Operand::Const(Const::Fn(self.cx.instance(*d, targs, false)))
            }
            HirExprKind::Const(d) => {
                let f = self.cx.instance(*d, vec![], true);
                self.call(Callee::Direct(f), vec![], ty)
            }
            HirExprKind::Unary(op, a) => {
                let a = self.expr(a);
                self.rv(ty, Rvalue::Unary(*op, a))
            }
            HirExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                self.short_circuit(*op, a, b)
            }
            HirExprKind::Binary(op, a, b) => {
                let v = self.ordered(&[a, b]);
                let [x, y]: [Operand; 2] = v.try_into().expect("two operands");
                self.rv(ty, Rvalue::Binary(*op, x, y))
            }
            HirExprKind::Assign { op, target, value } => {
                self.assign(*op, target, value);
                Operand::UNIT
            }
            HirExprKind::Call(callee, args) => {
                let (callee_op, args) = match &callee.kind {
                    HirExprKind::Fn(d, targs) => {
                        let targs = targs.iter().map(|t| self.ty(t)).collect();
                        (
                            Callee::Direct(self.cx.instance(*d, targs, false)),
                            self.ordered(&args.iter().collect::<Vec<_>>()),
                        )
                    }
                    _ => {
                        let all: Vec<&HirExpr> =
                            std::iter::once(&**callee).chain(args.iter()).collect();
                        let mut v = self.ordered(&all);
                        let c = v.remove(0);
                        (Callee::Indirect(c), v)
                    }
                };
                self.call(callee_op, args, ty)
            }
            HirExprKind::Builtin(b, args) => self.builtin(*b, args, ty),
            HirExprKind::Field(b, i) | HirExprKind::TupleField(b, i) => {
                let b = self.expr(b);
                self.rv(ty, Rvalue::Field(b, *i as u32))
            }
            HirExprKind::Index(b, i) => {
                let v = self.ordered(&[b, i]);
                let [x, y]: [Operand; 2] = v.try_into().expect("two operands");
                self.rv(ty, Rvalue::Index(x, y, true))
            }
            HirExprKind::Struct { def, fields } => {
                let n = self.cx.prog.struct_info(*def).map_or(0, |s| s.fields.len());
                let ops = self.fields_in_order(n, fields);
                self.rv(ty, Rvalue::Agg(AggKind::Struct(*def), ops))
            }
            HirExprKind::Variant {
                enum_def,
                variant,
                fields,
            } => {
                let n = self
                    .cx
                    .prog
                    .enum_info(*enum_def)
                    .map_or(0, |s| s.variants[*variant].fields.len());
                let ops = self.fields_in_order(n, fields);
                self.rv(
                    ty,
                    Rvalue::Agg(AggKind::Variant(*enum_def, *variant as u32), ops),
                )
            }
            HirExprKind::Tuple(xs) => {
                let ops = self.ordered(&xs.iter().collect::<Vec<_>>());
                self.rv(ty, Rvalue::Agg(AggKind::Tuple, ops))
            }
            HirExprKind::Array(xs) => {
                let ops = self.ordered(&xs.iter().collect::<Vec<_>>());
                self.rv(ty, Rvalue::Agg(AggKind::Array, ops))
            }
            HirExprKind::If(c, t, el) => self.if_(&ty, c, t, el.as_deref()),
            HirExprKind::Match(s, arms) => self.match_(&ty, s, arms),
            HirExprKind::Block(b) => self.block(b),
            HirExprKind::While(c, body) => {
                let (head, bodyb, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.goto(head);
                self.cur = Some(head);
                let cond = self.expr(c);
                self.set_term(Terminator::Branch {
                    cond,
                    then_bb: bodyb,
                    else_bb: exit,
                });
                self.cur = Some(bodyb);
                self.loops.push(LoopCtx {
                    brk: exit,
                    cont: head,
                    res: None,
                });
                self.expr(body);
                self.loops.pop();
                self.goto(head);
                self.cur = Some(exit);
                Operand::UNIT
            }
            HirExprKind::Loop(body) => {
                let (head, exit) = (self.new_block(), self.new_block());
                let res = self.join_temp(&ty);
                self.goto(head);
                self.cur = Some(head);
                self.loops.push(LoopCtx {
                    brk: exit,
                    cont: head,
                    res,
                });
                self.expr(body);
                self.loops.pop();
                self.goto(head);
                self.cur = Some(exit);
                res.map_or(Operand::UNIT, Operand::Local)
            }
            HirExprKind::Break(v) => {
                let val = v.as_ref().map(|x| self.expr(x));
                if let Some(ctx) = self.loops.last() {
                    let (brk, res) = (ctx.brk, ctx.res);
                    if let (Some(r), Some(val)) = (res, val) {
                        self.emit(StmtKind::Assign(r, Rvalue::Use(val)));
                    }
                    self.goto(brk);
                }
                Operand::UNIT
            }
            HirExprKind::Continue => {
                if let Some(ctx) = self.loops.last() {
                    let c = ctx.cont;
                    self.goto(c);
                }
                Operand::UNIT
            }
            HirExprKind::Return(v) => {
                let val = v.as_ref().map_or(Operand::UNIT, |x| self.expr(x));
                self.set_term(Terminator::Return(val));
                Operand::UNIT
            }
            HirExprKind::Cast(a) => {
                let a = self.expr(a);
                self.rv(ty, Rvalue::Cast(a))
            }
            HirExprKind::Error => {
                self.cx
                    .err
                    .get_or_insert("program contains error nodes".into());
                Operand::UNIT
            }
        }
    }

    fn call(&mut self, callee: Callee, args: Vec<Operand>, ty: Ty) -> Operand {
        let Some(b) = self.cur else {
            return Operand::UNIT;
        };
        let diverges = ty == Ty::Never;
        let dest = self.temp(ty);
        let target = self.new_block();
        self.f.blocks[b as usize].term = Terminator::Call {
            callee,
            args,
            dest,
            target,
            scope: 0,
            span: self.span,
        };
        self.cur = if diverges { None } else { Some(target) };
        Operand::Local(dest)
    }

    fn fields_in_order(&mut self, n: usize, fields: &[(usize, HirExpr)]) -> Vec<Operand> {
        let exprs: Vec<&HirExpr> = fields.iter().map(|(_, e)| e).collect();
        let vals = self.ordered(&exprs);
        let mut out = vec![Operand::UNIT; n];
        for ((i, _), v) in fields.iter().zip(vals) {
            if *i < n {
                out[*i] = v;
            }
        }
        out
    }

    fn builtin(&mut self, b: Builtin, args: &[HirExpr], ty: Ty) -> Operand {
        let ops = self.ordered(&args.iter().collect::<Vec<_>>());
        match b {
            Builtin::Len => self.rv(ty, Rvalue::Len(ops[0].clone())),
            Builtin::Panic => {
                self.rv(Ty::Never, Rvalue::Builtin(b, ops));
                self.set_term(Terminator::Unreachable);
                Operand::UNIT
            }
            _ => self.rv(ty, Rvalue::Builtin(b, ops)),
        }
    }
}
