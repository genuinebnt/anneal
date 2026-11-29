//! Calls and constants. `call_fn` checks the depth limit, gives the call a fresh vector
//! of local slots (`slot` maps a local's `DefId` to its index, counting from the function's
//! `locals_start`) and pushes a frame. The frames become the stack trace of a runtime error.
//!
//! A `const` is evaluated on first use and cached. Meeting it again while it is still
//! running would be a cycle, which the checker has already rejected (E0216),
//! so here it is an internal error.

use super::value::Value;
use super::{
    ConstState, Flow, Interp, R, RuntimeError, RuntimeErrorKind, TraceFrame, fail, internal,
};
use crate::sema::types::DefId;
use crate::source::Span;

impl Interp<'_> {
    pub(super) fn run_main(&mut self) -> Result<(), RuntimeError> {
        let Some(main) = self.prog.main else {
            return Err(RuntimeError {
                kind: RuntimeErrorKind::Internal,
                message: "no `main` function".into(),
                span: None,
                trace: vec![],
            });
        };
        match self.call_fn(main, vec![], self.prog.def(main).span) {
            Ok(_) => Ok(()),
            Err(Flow::Err(e)) => Err(*e),
            Err(_) => Err(RuntimeError {
                kind: RuntimeErrorKind::Internal,
                message: "stray control flow".into(),
                span: None,
                trace: vec![],
            }),
        }
    }

    pub(super) fn slot(&self, d: DefId) -> R<usize> {
        let i =
            d.0.checked_sub(self.base)
                .map(|i| i as usize)
                .filter(|i| *i < self.locals.len());
        i.ok_or_else(|| internal("local out of range"))
    }

    pub(super) fn call_fn(&mut self, def: DefId, args: Vec<Value>, call_site: Span) -> R<Value> {
        let prog = self.prog;
        let Some(f) = prog.fn_by_def(def) else {
            return Err(internal("call of unknown function"));
        };
        if self.frames.len() >= self.max_depth {
            return Err(fail(
                RuntimeErrorKind::DepthLimit,
                format!("recursion depth limit ({}) exceeded", self.max_depth),
                call_site,
            ));
        }
        let saved = std::mem::replace(&mut self.locals, vec![Value::Unit; f.locals_len as usize]);
        let saved_base = std::mem::replace(&mut self.base, f.locals_start);
        self.frames.push(TraceFrame {
            function: f.name.clone(),
            call_site,
            inlined: false,
        });
        let mut res = (|| {
            for (p, a) in f.params.iter().zip(args) {
                let i = self.slot(*p)?;
                self.locals[i] = a;
            }
            match self.eval(&f.body) {
                Ok(v) | Err(Flow::Return(v)) => Ok(v),
                Err(e) => Err(e),
            }
        })();
        if let Err(Flow::Err(e)) = &mut res
            && e.trace.is_empty()
        {
            e.trace = self.frames.iter().rev().cloned().collect();
        }
        self.frames.pop();
        self.locals = saved;
        self.base = saved_base;
        res
    }

    pub(super) fn eval_const(&mut self, def: DefId) -> R<Value> {
        match self.consts.get(&def) {
            Some(ConstState::Done(v)) => return Ok(v.clone()),
            Some(ConstState::Running) => return Err(internal("cyclic constant")),
            None => {}
        }
        let prog = self.prog;
        let Some(c) = prog.const_by_def(def) else {
            return Err(internal("unknown constant"));
        };
        self.consts.insert(def, ConstState::Running);
        let saved = std::mem::replace(&mut self.locals, vec![Value::Unit; c.locals_len as usize]);
        let saved_base = std::mem::replace(&mut self.base, c.locals_start);
        let r = self.eval(&c.body);
        self.locals = saved;
        self.base = saved_base;
        let v = r?;
        self.consts.insert(def, ConstState::Done(v.clone()));
        Ok(v)
    }

    pub(super) fn as_int(v: Value) -> R<i64> {
        match v {
            Value::Int(i) => Ok(i),
            _ => Err(internal("expected int")),
        }
    }
    pub(super) fn as_bool(v: Value) -> R<bool> {
        match v {
            Value::Bool(b) => Ok(b),
            _ => Err(internal("expected bool")),
        }
    }
}
