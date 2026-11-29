//! Back end B, part one: compile the same AST to bytecode. Locals live in stack slots; a variable captured by an
//! inner function becomes an upvalue, clox-style. Classes are not supported: compiling one reports
//! "unsupported" and the differential test skips that program.

use std::rc::Rc;

use crate::ast::{Expr, FunDecl, Name, Stmt, UnOp};
use crate::bytecode::{Op, Proto};
use crate::value::Value;

pub(crate) struct Local {
    name: Rc<str>,
    depth: usize,
    captured: bool,
}
struct LoopCtx {
    depth: usize, // scope depth at loop entry: locals deeper than this die on break/continue
    breaks: Vec<usize>,
    continues: Vec<usize>,
}
struct FnState {
    name: Rc<str>,
    arity: usize,
    code: Vec<Op>,
    lines: Vec<u32>,
    consts: Vec<Value>,
    protos: Vec<Rc<Proto>>,
    upvals: Vec<(bool, usize)>,
    locals: Vec<Local>,
    depth: usize,
    loops: Vec<LoopCtx>,
}
impl FnState {
    fn new(name: Rc<str>, depth: usize) -> FnState {
        // slot 0 holds the callee itself, as in clox, so locals start at 1
        let slot0 = Local {
            name: Rc::from(""),
            depth: 0,
            captured: false,
        };
        FnState {
            name,
            arity: 0,
            code: vec![],
            lines: vec![],
            consts: vec![],
            protos: vec![],
            upvals: vec![],
            locals: vec![slot0],
            depth,
            loops: vec![],
        }
    }
}
pub(crate) struct Compiler {
    fns: Vec<FnState>,
}
type CR = Result<(), String>;

impl Compiler {
    fn f(&mut self) -> &mut FnState {
        self.fns
            .last_mut()
            .expect("compiler always has an active function")
    }
    fn emit(&mut self, op: Op, line: u32) -> usize {
        let f = self.f();
        f.code.push(op);
        // 0 means "no position of its own" (pops, jumps, constants): it belongs to the line before it.
        let line = match line {
            0 => f.lines.last().copied().unwrap_or(1),
            n => n,
        };
        f.lines.push(line);
        f.code.len() - 1
    }
    fn here(&mut self) -> usize {
        self.f().code.len()
    }
    fn patch(&mut self, at: usize) {
        let target = self.here();
        match &mut self.f().code[at] {
            Op::Jump(t) | Op::JumpIfFalse(t) => *t = target,
            _ => {}
        }
    }
    fn constant(&mut self, v: Value) -> usize {
        let f = self.f();
        f.consts.push(v);
        f.consts.len() - 1
    }
    fn name_const(&mut self, n: &str) -> usize {
        self.constant(Value::Str(Rc::from(n)))
    }
    fn end_scope(&mut self, line: u32) {
        self.f().depth -= 1;
        loop {
            let f = self.f();
            let d = f.depth;
            match f.locals.last() {
                Some(l) if l.depth > d => {
                    let op = if l.captured {
                        Op::CloseUpvalue
                    } else {
                        Op::Pop
                    };
                    f.locals.pop();
                    self.emit(op, line);
                }
                _ => break,
            }
        }
    }
    /// Pops for locals that die when jumping out of loop bodies (without forgetting them: the code after the jump still uses them).
    fn emit_exits(&mut self, depth: usize, line: u32) {
        let ops: Vec<Op> = self
            .f()
            .locals
            .iter()
            .rev()
            .take_while(|l| l.depth > depth)
            .map(|l| {
                if l.captured {
                    Op::CloseUpvalue
                } else {
                    Op::Pop
                }
            })
            .collect();
        for op in ops {
            self.emit(op, line);
        }
    }
    fn add_local(&mut self, name: Rc<str>) {
        let depth = self.f().depth;
        self.f().locals.push(Local {
            name,
            depth,
            captured: false,
        });
    }
    fn resolve_local(&self, fi: usize, name: &str) -> Option<usize> {
        self.fns[fi].locals.iter().rposition(|l| &*l.name == name)
    }
    fn resolve_upvalue(&mut self, fi: usize, name: &str) -> Option<usize> {
        if fi == 0 {
            return None;
        }
        if let Some(slot) = self.resolve_local(fi - 1, name) {
            self.fns[fi - 1].locals[slot].captured = true;
            return Some(self.add_upvalue(fi, true, slot));
        }
        let up = self.resolve_upvalue(fi - 1, name)?;
        Some(self.add_upvalue(fi, false, up))
    }
    fn add_upvalue(&mut self, fi: usize, is_local: bool, index: usize) -> usize {
        let ups = &mut self.fns[fi].upvals;
        match ups.iter().position(|u| *u == (is_local, index)) {
            Some(i) => i,
            None => {
                ups.push((is_local, index));
                ups.len() - 1
            }
        }
    }
    fn load_var(&mut self, name: &str, line: u32) {
        let fi = self.fns.len() - 1;
        let op = if let Some(s) = self.resolve_local(fi, name) {
            Op::GetLocal(s)
        } else if let Some(u) = self.resolve_upvalue(fi, name) {
            Op::GetUpvalue(u)
        } else {
            Op::GetGlobal(self.name_const(name))
        };
        self.emit(op, line);
    }
    fn store_var(&mut self, name: &str, line: u32) {
        let fi = self.fns.len() - 1;
        let op = if let Some(s) = self.resolve_local(fi, name) {
            Op::SetLocal(s)
        } else if let Some(u) = self.resolve_upvalue(fi, name) {
            Op::SetUpvalue(u)
        } else {
            Op::SetGlobal(self.name_const(name))
        };
        self.emit(op, line);
    }

    fn stmts(&mut self, ss: &[Stmt]) -> CR {
        ss.iter().try_for_each(|s| self.stmt(s))
    }
    /// Bind the value on top of the stack to `n`: a global definition at depth 0, otherwise the value simply stays as a new local slot.
    fn bind_name(&mut self, n: &Name) {
        if self.f().depth == 0 {
            let c = self.name_const(&n.name);
            self.emit(Op::DefGlobal(c), n.span.line);
        } else {
            self.add_local(n.name.clone());
        }
    }
    fn stmt(&mut self, s: &Stmt) -> CR {
        match s {
            Stmt::Expr(e) => {
                self.expr(e)?;
                self.emit(Op::Pop, 0);
            }
            Stmt::Var(n, init) => {
                match init {
                    Some(e) => self.expr(e)?,
                    None => {
                        self.emit(Op::Nil, n.span.line);
                    }
                }
                self.bind_name(n);
            }
            Stmt::Block(ss) => {
                self.f().depth += 1;
                self.stmts(ss)?;
                self.end_scope(0);
            }
            Stmt::If(c, t, e) => {
                self.expr(c)?;
                let to_else = self.emit(Op::JumpIfFalse(0), 0);
                self.emit(Op::Pop, 0);
                self.stmt(t)?;
                let to_end = self.emit(Op::Jump(0), 0);
                self.patch(to_else);
                self.emit(Op::Pop, 0);
                if let Some(e) = e {
                    self.stmt(e)?;
                }
                self.patch(to_end);
            }
            Stmt::While(c, body, incr) => self.while_loop(c, body, incr.as_ref())?,
            Stmt::Break(sp) | Stmt::Continue(sp) => {
                let depth = self.f().loops.last().map(|l| l.depth).unwrap_or(0);
                self.emit_exits(depth, sp.line);
                let j = self.emit(Op::Jump(0), sp.line);
                if let Some(l) = self.f().loops.last_mut() {
                    if matches!(s, Stmt::Break(_)) {
                        l.breaks.push(j)
                    } else {
                        l.continues.push(j)
                    }
                }
            }
            Stmt::Return(sp, v) => {
                match v {
                    Some(e) => self.expr(e)?,
                    None => {
                        self.emit(Op::Nil, sp.line);
                    }
                }
                self.emit(Op::Return, sp.line);
            }
            Stmt::Fun(d) => {
                if self.f().depth > 0 {
                    self.add_local(d.name.name.clone()); // declared first so the body can refer to itself
                }
                let line = d.name.span.line;
                self.function(d)?;
                if self.f().depth == 0 {
                    let c = self.name_const(&d.name.name);
                    self.emit(Op::DefGlobal(c), line);
                }
            }
            Stmt::Class(_) => return Err("the bytecode back end does not support classes".into()),
        }
        Ok(())
    }
    fn while_loop(&mut self, c: &Expr, body: &Stmt, incr: Option<&Expr>) -> CR {
        let start = self.here();
        self.expr(c)?;
        let exit = self.emit(Op::JumpIfFalse(0), 0);
        self.emit(Op::Pop, 0);
        let depth = self.f().depth;
        self.f().loops.push(LoopCtx {
            depth,
            breaks: vec![],
            continues: vec![],
        });
        self.stmt(body)?;
        let ctx = self.f().loops.pop().expect("loop context pushed above");
        for j in ctx.continues {
            self.patch(j); // `continue` jumps here: to the increment (or straight back to the condition)
        }
        if let Some(i) = incr {
            self.expr(i)?;
            self.emit(Op::Pop, 0);
        }
        self.emit(Op::Loop(start), 0);
        self.patch(exit);
        self.emit(Op::Pop, 0);
        for j in ctx.breaks {
            self.patch(j); // `break` jumps past the loop (the condition was already popped on that path)
        }
        Ok(())
    }
    fn function(&mut self, d: &FunDecl) -> CR {
        let mut st = FnState::new(d.name.name.clone(), 1);
        st.arity = d.params.len();
        self.fns.push(st);
        for p in &d.params {
            self.add_local(p.name.clone());
        }
        self.stmts(&d.body)?;
        let line = d.name.span.line;
        self.emit(Op::Nil, line);
        self.emit(Op::Return, line);
        let st = self.fns.pop().expect("function state pushed above");
        let proto = Rc::new(Proto {
            name: st.name,
            arity: st.arity,
            code: st.code,
            lines: st.lines,
            consts: st.consts,
            protos: st.protos,
            upvals: st.upvals,
        });
        let f = self.f();
        f.protos.push(proto);
        let idx = f.protos.len() - 1;
        self.emit(Op::Closure(idx), line);
        Ok(())
    }
    fn expr(&mut self, e: &Expr) -> CR {
        match e {
            Expr::Nil => {
                self.emit(Op::Nil, 0);
            }
            Expr::Bool(b) => {
                self.emit(if *b { Op::True } else { Op::False }, 0);
            }
            Expr::Num(n) => {
                let c = self.constant(Value::Num(*n));
                self.emit(Op::Const(c), 0);
            }
            Expr::Str(s) => {
                let c = self.constant(Value::Str(s.clone()));
                self.emit(Op::Const(c), 0);
            }
            Expr::Var(n) => self.load_var(&n.name, n.span.line),
            Expr::Assign(n, v) => {
                self.expr(v)?;
                self.store_var(&n.name, n.span.line);
            }
            Expr::Unary(op, x, sp) => {
                self.expr(x)?;
                self.emit(if *op == UnOp::Neg { Op::Neg } else { Op::Not }, sp.line);
            }
            Expr::Binary(l, op, r, sp) => {
                self.expr(l)?;
                self.expr(r)?;
                self.emit(Op::Bin(*op), sp.line);
            }
            Expr::Logical(l, is_and, r) => {
                self.expr(l)?;
                if *is_and {
                    let end = self.emit(Op::JumpIfFalse(0), 0); // false: keep the left value as the result
                    self.emit(Op::Pop, 0);
                    self.expr(r)?;
                    self.patch(end);
                } else {
                    let rhs = self.emit(Op::JumpIfFalse(0), 0);
                    let end = self.emit(Op::Jump(0), 0); // truthy: keep the left value
                    self.patch(rhs);
                    self.emit(Op::Pop, 0);
                    self.expr(r)?;
                    self.patch(end);
                }
            }
            Expr::Call(c, args, sp) => {
                self.expr(c)?;
                for a in args {
                    self.expr(a)?;
                }
                self.emit(Op::Call(args.len()), sp.line);
            }
            Expr::Get(..) | Expr::Set(..) | Expr::This(_) | Expr::Super(..) => {
                return Err("the bytecode back end does not support classes".into());
            }
        }
        Ok(())
    }
}

pub(crate) fn compile(prog: &[Stmt]) -> Result<Rc<Proto>, String> {
    let mut c = Compiler {
        fns: vec![FnState::new(Rc::from("script"), 0)],
    };
    c.stmts(prog)?;
    c.emit(Op::Nil, 0);
    c.emit(Op::Return, 0);
    let st = c.fns.pop().expect("script state");
    Ok(Rc::new(Proto {
        name: st.name,
        arity: 0,
        code: st.code,
        lines: st.lines,
        consts: st.consts,
        protos: st.protos,
        upvals: st.upvals,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::scan;
    use crate::parser::Parser;

    fn compiled(src: &str) -> Result<Rc<Proto>, String> {
        compile(&Parser::new(scan(src).0).program())
    }

    #[test]
    fn a_function_becomes_a_nested_prototype() {
        let script = compiled("fun add(a, b) { return a + b; } print(add(1, 2));").unwrap();
        assert_eq!(script.protos.len(), 1);
        assert_eq!(
            (&*script.protos[0].name, script.protos[0].arity),
            ("add", 2)
        );
        assert_eq!(
            script.code.len(),
            script.lines.len(),
            "every instruction has a source line"
        );
    }

    #[test]
    fn classes_are_unsupported() {
        let Err(e) = compiled("class A {}") else {
            panic!("a class compiled")
        };
        assert!(e.contains("does not support classes"), "{e}");
    }
}
