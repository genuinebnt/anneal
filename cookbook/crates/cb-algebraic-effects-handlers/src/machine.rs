//! (c) The stack machine. The continuation is an explicit `Vec<Frame>`; a handler is a marker frame, and `perform`
//! cuts the vector at the marker: the cut-off segment IS the continuation. Multi-shot copies it on each
//! resume; one-shot moves it and rejects a second resume. An op nobody handles suspends the machine for the
//! host.

use std::cell::RefCell;
use std::rc::Rc;

use crate::syntax::{E, Handler, Name, Op, T};
use crate::value::{
    Env, Obs, Val, World, append, bind_var, call_env, closure, cons, find, int, prim, render,
    unhandled, view,
};

pub(crate) type V = Val<Resumption>;
type En = Env<Resumption>;
/// "What to do with the value being returned." All data, all cheap to clone.
#[derive(Clone)]
enum Frame {
    /// evaluate the second operand next
    Second(Two, T, En),
    /// both operands are known after this value
    Combine(Two, V),
    If(T, T, En),
    Let(Name, T, En),
    Match(T, Name, Name, T, En),
    Print,
    Perform(Name),
    /// the delimiter
    Handle(Rc<Handler>, En),
}
#[derive(Clone, Copy)]
enum Two {
    Prim(Op),
    Cons,
    Append,
    Apply,
}
/// A captured stack segment, outermost frame (the handler marker) first.
pub(crate) struct Resumption {
    /// `None` once a one-shot continuation has been used
    segment: RefCell<Option<Vec<Frame>>>,
}
enum Control {
    Eval(T, En),
    Return(V),
}
#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub captures: usize,
    pub frames_copied: usize,
}
pub(crate) struct Machine {
    control: Control,
    stack: Vec<Frame>,
    one_shot: bool,
    stats: Stats,
    world: Rc<World>,
}
pub(crate) enum Stop {
    Done(V),
    /// no handler in the program wants this op: the host decides, and may call `resume` on (a copy of) the machine
    // The op's argument. A host may read it; the resumable parser's `next` carries a dummy 0, so nothing here does.
    Suspended(Name, #[allow(dead_code)] V),
}
impl Machine {
    pub(crate) fn new(program: &T, one_shot: bool) -> Machine {
        Machine {
            control: Control::Eval(program.clone(), None),
            stack: vec![],
            one_shot,
            stats: Stats::default(),
            world: Rc::default(),
        }
    }
    /// An independent copy of a suspended computation: the host-level form of multi-shot. It copies the stack but shares values, which is
    /// safe in multi-shot mode (captured segments are never mutated).
    pub(crate) fn fork(&self) -> Machine {
        let control = match &self.control {
            Control::Eval(e, env) => Control::Eval(e.clone(), env.clone()),
            Control::Return(v) => Control::Return(v.clone()),
        };
        let world = World {
            log: RefCell::new(self.world.log.borrow().clone()),
            performs: self.world.performs.clone(),
        };
        Machine {
            control,
            stack: self.stack.clone(),
            one_shot: self.one_shot,
            stats: self.stats,
            world: Rc::new(world),
        }
    }
    pub(crate) fn resume(&mut self, value: V) {
        self.control = Control::Return(value);
    }
    pub(crate) fn run(&mut self) -> Result<Stop, String> {
        loop {
            let control = std::mem::replace(&mut self.control, Control::Return(Val::Nil));
            match control {
                Control::Eval(e, env) => self.eval(&e, env)?,
                Control::Return(v) => match self.stack.pop() {
                    None => return Ok(Stop::Done(v)),
                    Some(Frame::Perform(op)) => {
                        self.world.count_perform()?;
                        if let Some(stop) = self.perform(op, v)? {
                            return Ok(stop);
                        }
                    }
                    Some(frame) => self.ret(frame, v)?,
                },
            }
        }
    }
    fn go(&mut self, e: &T, env: &En) {
        self.control = Control::Eval(e.clone(), env.clone());
    }
    fn value(&mut self, v: V) {
        self.control = Control::Return(v);
    }
    fn two(&mut self, op: Two, a: &T, b: &T, env: En) {
        self.stack.push(Frame::Second(op, b.clone(), env.clone()));
        self.go(a, &env);
    }
    fn eval(&mut self, e: &E, env: En) -> Result<(), String> {
        match e {
            E::Int(n) => self.value(Val::Int(*n)),
            E::Nil => self.value(Val::Nil),
            E::Var(x) => self.value(find(&env, x)?),
            E::Fn(x, b) => self.value(closure(None, x, b, &env)),
            E::Rec(f, x, b, rest) => {
                let env = bind_var(&env, f, closure(Some(f), x, b, &env));
                self.go(rest, &env);
            }
            E::Prim(o, a, b) => self.two(Two::Prim(*o), a, b, env),
            E::Cons(a, b) => self.two(Two::Cons, a, b, env),
            E::Append(a, b) => self.two(Two::Append, a, b, env),
            E::App(f, a) => self.two(Two::Apply, f, a, env),
            E::If(c, t, f) => {
                self.stack
                    .push(Frame::If(t.clone(), f.clone(), env.clone()));
                self.go(c, &env);
            }
            E::Let(x, d, b) => {
                self.stack
                    .push(Frame::Let(x.clone(), b.clone(), env.clone()));
                self.go(d, &env);
            }
            E::Match(l, nil, h, t, other) => {
                self.stack.push(Frame::Match(
                    nil.clone(),
                    h.clone(),
                    t.clone(),
                    other.clone(),
                    env.clone(),
                ));
                self.go(l, &env);
            }
            E::Print(a) => {
                self.stack.push(Frame::Print);
                self.go(a, &env);
            }
            E::Perform(op, a) => {
                self.stack.push(Frame::Perform(op.clone()));
                self.go(a, &env);
            }
            E::Handle(body, h) => {
                self.stack.push(Frame::Handle(h.clone(), env.clone()));
                self.go(body, &env);
            }
        }
        Ok(())
    }
    fn ret(&mut self, frame: Frame, v: V) -> Result<(), String> {
        match frame {
            Frame::Second(op, b, env) => {
                self.stack.push(Frame::Combine(op, v));
                self.go(&b, &env);
            }
            Frame::Combine(op, first) => match op {
                Two::Prim(o) => self.value(prim(o, &first, &v)?),
                Two::Cons => self.value(cons(first, v)),
                Two::Append => self.value(append(&first, v)?),
                Two::Apply => self.apply(first, v)?,
            },
            Frame::If(t, f, env) => self.go(if int(&v)? != 0 { &t } else { &f }, &env),
            Frame::Let(x, b, env) => self.go(&b, &bind_var(&env, &x, v)),
            Frame::Match(nil, h, t, other, env) => match view(&v)? {
                None => self.go(&nil, &env),
                Some((hv, tv)) => self.go(&other, &bind_var(&bind_var(&env, &h, hv), &t, tv)),
            },
            Frame::Print => {
                self.world.print(&v);
                self.value(v);
            }
            // the body finished normally: run the return clause outside the handler
            Frame::Handle(h, env) => self.go(&h.ret.1, &bind_var(&env, &h.ret.0, v)),
            Frame::Perform(_) => unreachable!("handled by `run`"),
        }
        Ok(())
    }
    fn apply(&mut self, f: V, a: V) -> Result<(), String> {
        match f {
            Val::Fun(c) => self.go(&c.body, &call_env(&c, a)),
            Val::Resume(r) => {
                if self.one_shot {
                    let segment = r
                        .segment
                        .borrow_mut()
                        .take()
                        .ok_or("continuation resumed twice")?;
                    self.stack.extend(segment); // moved, not copied
                } else {
                    let segment = r.segment.borrow();
                    let segment = segment
                        .as_ref()
                        .expect("multi-shot segments are never taken");
                    self.stats.frames_copied += segment.len();
                    self.stack.extend_from_slice(segment);
                }
                self.value(a);
            }
            _ => return Err("type error: calling a non-function".into()),
        }
        Ok(())
    }
    fn perform(&mut self, op: Name, arg: V) -> Result<Option<Stop>, String> {
        let marker = self
            .stack
            .iter()
            .rposition(|f| matches!(f, Frame::Handle(h, _) if h.clause(&op).is_some()));
        let Some(at) = marker else {
            return Ok(Some(Stop::Suspended(op, arg)));
        };
        let segment = self.stack.split_off(at);
        let Frame::Handle(h, env) = &segment[0] else {
            unreachable!("position of a handler")
        };
        let (h, env) = (h.clone(), env.clone());
        let clause = h.clause(&op).expect("checked above");
        self.stats.captures += 1;
        let resume = Val::Resume(Rc::new(Resumption {
            segment: RefCell::new(Some(segment)),
        }));
        self.go(
            &clause.body,
            &bind_var(&bind_var(&env, &clause.param, arg), &clause.k, resume),
        );
        Ok(None)
    }
}
pub fn run_with(program: &T, one_shot: bool) -> (Obs, Stats) {
    let mut m = Machine::new(program, one_shot);
    let result = match m.run() {
        Ok(Stop::Done(v)) => Ok(render(&v)),
        Ok(Stop::Suspended(op, _)) => Err(unhandled(&op)),
        Err(e) => Err(e),
    };
    (
        Obs {
            result,
            log: m.world.log.borrow().clone(),
            performs: m.world.performs.get(),
        },
        m.stats,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    const TWICE: &str = "(handle (+ (if (perform choose 0) 1 2) 10) (return x (cons x nil)) (choose u k (++ (k 0) (k 1))))";

    #[test]
    fn multi_shot_resumes_a_continuation_twice() {
        let (o, stats) = run_with(&parse(TWICE), false);
        assert_eq!(o.result, Ok("[12 11]".to_string()));
        assert_eq!(stats.captures, 1);
    }

    #[test]
    fn one_shot_refuses_a_second_resume() {
        let (o, _) = run_with(&parse(TWICE), true);
        assert_eq!(o.result, Err("continuation resumed twice".to_string()));
    }

    #[test]
    fn the_host_handles_what_the_program_does_not() {
        let mut m = Machine::new(&parse("(+ (perform ask 0) 1)"), false);
        assert!(matches!(m.run(), Ok(Stop::Suspended(op, _)) if &*op == "ask"));
        let mut copy = m.fork();
        m.resume(Val::Int(41));
        assert!(matches!(m.run(), Ok(Stop::Done(Val::Int(42)))));
        copy.resume(Val::Int(1));
        assert!(
            matches!(copy.run(), Ok(Stop::Done(Val::Int(2)))),
            "a copy resumes on its own"
        );
    }
}
