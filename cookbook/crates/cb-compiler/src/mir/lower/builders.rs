//! Builders: the small steps every lowering rule is made of.
//!
//! `new_block` and `temp` add a block or a local. `emit` appends a statement to the current
//! block and `set_term` ends it, leaving `cur == None` until code picks the next block.
//! At an unreachable point (`cur == None`) both do nothing, so dead code never reaches the MIR.
//! `assign_to` retargets a fresh temporary instead of emitting a copy. `ordered` keeps
//! left-to-right evaluation honest: a named local that a later operand reassigns is copied first.

use super::FnLower;
use crate::mir::*;
use crate::sema::hir::*;

/// Direct sub-expressions, in evaluation order.
fn children(e: &HirExpr) -> Vec<&HirExpr> {
    use HirExprKind::*;
    match &e.kind {
        Lit(_) | Local(_) | Fn(..) | Const(_) | Continue | Error => vec![],
        Unary(_, a) | Field(a, _) | TupleField(a, _) | Cast(a) | Loop(a) => vec![a],
        Binary(_, a, b) | Index(a, b) | While(a, b) => vec![a, b],
        Assign { target, value, .. } => vec![value, target],
        Call(c, args) => std::iter::once(&**c).chain(args.iter()).collect(),
        Builtin(_, xs) | Tuple(xs) | Array(xs) => xs.iter().collect(),
        Struct { fields, .. } | Variant { fields, .. } => fields.iter().map(|(_, x)| x).collect(),
        If(c, t, el) => [&**c, &**t].into_iter().chain(el.as_deref()).collect(),
        Match(s, arms) => std::iter::once(&**s)
            .chain(
                arms.iter()
                    .flat_map(|a| a.guard.iter().chain(std::iter::once(&a.body))),
            )
            .collect(),
        Block(b) => b
            .stmts
            .iter()
            .map(|s| match s {
                HirStmt::Let { init, .. } => init,
                HirStmt::Expr(x) => x,
            })
            .chain(b.tail.as_deref())
            .collect(),
        Break(x) | Return(x) => x.as_deref().into_iter().collect(),
    }
}

fn has_assign(e: &HirExpr) -> bool {
    matches!(e.kind, HirExprKind::Assign { .. }) || children(e).into_iter().any(has_assign)
}

impl FnLower<'_, '_> {
    pub(super) fn ty(&self, t: &Ty) -> Ty {
        t.subst(&self.map)
    }
    pub(super) fn local_of(&mut self, d: DefId) -> LocalId {
        if let Some(&l) = self.locals.get(&d) {
            return l;
        }
        let info = self.cx.prog.def(d);
        let ty = info.ty.as_ref().map(|t| self.ty(t)).unwrap_or(Ty::Unit);
        self.f.locals.push(LocalDecl {
            ty,
            name: Some(info.name.clone()),
        });
        let l = (self.f.locals.len() - 1) as LocalId;
        self.locals.insert(d, l);
        l
    }
    pub(super) fn new_block(&mut self) -> BlockId {
        self.f
            .blocks
            .push(Block::new(vec![], Terminator::Unreachable));
        (self.f.blocks.len() - 1) as BlockId
    }
    pub(super) fn temp(&mut self, ty: Ty) -> LocalId {
        self.f.new_local(ty)
    }
    pub(super) fn emit(&mut self, kind: StmtKind) {
        if let Some(b) = self.cur {
            self.f.blocks[b as usize]
                .stmts
                .push(Stmt::at(kind, 0, self.span));
        }
    }
    pub(super) fn set_term(&mut self, t: Terminator) {
        if let Some(b) = self.cur.take() {
            self.f.blocks[b as usize].term = t;
        }
    }
    pub(super) fn goto(&mut self, b: BlockId) {
        self.set_term(Terminator::Goto(b));
    }
    pub(super) fn rv(&mut self, ty: Ty, rv: Rvalue) -> Operand {
        let t = self.temp(ty);
        self.emit(StmtKind::Assign(t, rv));
        Operand::Local(t)
    }
    /// A join temporary that several paths assign.
    pub(super) fn join_temp(&mut self, ty: &Ty) -> Option<LocalId> {
        if matches!(ty, Ty::Unit | Ty::Never) {
            return None;
        }
        let t = self.temp(ty.clone());
        self.multi.insert(t);
        Some(t)
    }
    pub(super) fn is_named(&self, o: &Operand) -> bool {
        matches!(o, Operand::Local(l) if self.f.locals[*l as usize].name.is_some())
    }

    /// `dest = op`, retargeting the defining statement of a fresh temporary
    /// instead of emitting a copy.
    pub(super) fn assign_to(&mut self, dest: LocalId, op: Operand) {
        if let (Some(b), Operand::Local(t)) = (self.cur, &op)
            && self.f.locals[*t as usize].name.is_none()
            && !self.multi.contains(t)
            && let Some(Stmt {
                kind: StmtKind::Assign(d, _),
                ..
            }) = self.f.blocks[b as usize].stmts.last_mut()
            && d == t
        {
            *d = dest;
            return;
        }
        self.emit(StmtKind::Assign(dest, Rvalue::Use(op)));
    }

    /// Evaluate left to right; a named local that a *later* sibling might
    /// reassign is copied first so the earlier operand keeps its old value.
    pub(super) fn ordered(&mut self, es: &[&HirExpr]) -> Vec<Operand> {
        let mut out = Vec::with_capacity(es.len());
        for (i, e) in es.iter().enumerate() {
            let mut o = self.expr(e);
            if self.is_named(&o) && es[i + 1..].iter().any(|x| has_assign(x)) {
                let ty = self.ty(&e.ty);
                o = self.rv(ty, Rvalue::Use(o));
            }
            out.push(o);
        }
        out
    }
}
