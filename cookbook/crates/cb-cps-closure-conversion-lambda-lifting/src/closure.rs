//! Stage 3, CLOSURE CONVERSION: every lambda becomes closed top-level code plus a FLAT record of the free variables
//! it captures. The converted program runs on its own machine, so the meaning is checked again.

use std::collections::BTreeSet;
use std::rc::Rc;

use crate::lang::{E, Name, Op};
use crate::names::free_vars;

/// Closure-converted terms. There is no lambda and no free variable: only locals, slots of the own closure record, and code labels.
#[derive(Debug, Clone)]
pub(crate) enum C {
    Int(i64),
    Local(Name),
    /// slot of the current closure record
    Env(usize),
    /// the current closure itself (recursion)
    Itself,
    Prim(Op, Box<C>, Box<C>),
    If(Box<C>, Box<C>, Box<C>),
    MakeClosure(usize, Vec<C>),
    Call(Box<C>, Vec<C>),
    Let(Name, Box<C>, Box<C>),
    Halt(Box<C>),
}
pub(crate) struct Code {
    pub(crate) params: Vec<Name>,
    pub(crate) captured: Vec<Name>,
    pub(crate) body: Rc<C>,
}
pub(crate) struct Closed {
    pub(crate) codes: Vec<Code>,
    pub(crate) main: C,
}
struct Scope {
    locals: Vec<Name>,
    slots: Vec<Name>,
    me: Option<Name>,
}
fn access(x: &Name, s: &Scope) -> C {
    if s.locals.contains(x) {
        C::Local(x.clone())
    } else if s.me.as_ref() == Some(x) {
        C::Itself
    } else {
        C::Env(
            s.slots
                .iter()
                .position(|y| y == x)
                .unwrap_or_else(|| panic!("{x} was not captured")),
        )
    }
}
/// Requires unique binders.
fn close(e: &E, s: &mut Scope, codes: &mut Vec<Code>) -> C {
    match e {
        E::Int(k) => C::Int(*k),
        E::Var(x) => access(x, s),
        E::Prim(o, a, b) => C::Prim(
            *o,
            Box::new(close(a, s, codes)),
            Box::new(close(b, s, codes)),
        ),
        E::If(c, t, f) => C::If(
            Box::new(close(c, s, codes)),
            Box::new(close(t, s, codes)),
            Box::new(close(f, s, codes)),
        ),
        E::App(f, a) => C::Call(
            Box::new(close(f, s, codes)),
            a.iter().map(|x| close(x, s, codes)).collect(),
        ),
        E::Halt(a) => C::Halt(Box::new(close(a, s, codes))),
        E::Let(x, d, b) => {
            let d2 = close(d, s, codes);
            s.locals.push(x.clone());
            C::Let(x.clone(), Box::new(d2), Box::new(close(b, s, codes)))
        }
        E::Lam(ps, b) => make_closure(None, ps, b, free_vars(e), s, codes),
        E::LetRec(f, ps, fb, rest) => {
            let mut fv = free_vars(&E::Lam(ps.clone(), fb.clone()));
            fv.remove(f);
            let made = make_closure(Some(f), ps, fb, fv, s, codes);
            s.locals.push(f.clone());
            C::Let(f.clone(), Box::new(made), Box::new(close(rest, s, codes)))
        }
    }
}
fn make_closure(
    me: Option<&Name>,
    ps: &[Name],
    body: &E,
    fv: BTreeSet<Name>,
    outer: &mut Scope,
    codes: &mut Vec<Code>,
) -> C {
    let slots: Vec<Name> = fv.into_iter().collect();
    let record = slots.iter().map(|x| access(x, outer)).collect();
    let mut inner = Scope {
        locals: ps.to_vec(),
        slots: slots.clone(),
        me: me.cloned(),
    };
    let body = close(body, &mut inner, codes);
    codes.push(Code {
        params: ps.to_vec(),
        captured: slots,
        body: Rc::new(body),
    });
    C::MakeClosure(codes.len() - 1, record)
}
pub(crate) fn close_program(e: &E) -> Closed {
    let mut codes = vec![];
    let main = close(
        e,
        &mut Scope {
            locals: vec![],
            slots: vec![],
            me: None,
        },
        &mut codes,
    );
    Closed { codes, main }
}
fn c_kids(c: &C) -> Vec<&C> {
    match c {
        C::Int(_) | C::Local(_) | C::Env(_) | C::Itself => vec![],
        C::Prim(_, a, b) => vec![a, b],
        C::If(a, b, d) => vec![a, b, d],
        C::MakeClosure(_, a) => a.iter().collect(),
        C::Call(f, a) => std::iter::once(&**f).chain(a).collect(),
        C::Let(_, d, b) => vec![d, b],
        C::Halt(a) => vec![a],
    }
}
fn c_size(c: &C) -> usize {
    1 + c_kids(c).iter().map(|k| c_size(k)).sum::<usize>()
}
/// Every code block mentions only its parameters, its own lets, and slots its record really has.
fn is_closed_code(c: &C, locals: &mut Vec<Name>, slots: usize, codes: &[Code]) -> bool {
    match c {
        C::Local(x) => locals.contains(x),
        C::Env(i) => *i < slots,
        C::Let(x, d, b) => {
            let ok = is_closed_code(d, locals, slots, codes);
            locals.push(x.clone());
            let ok = ok && is_closed_code(b, locals, slots, codes);
            locals.pop();
            ok
        }
        C::MakeClosure(l, a) => {
            codes[*l].captured.len() == a.len()
                && a.iter().all(|x| is_closed_code(x, locals, slots, codes))
        }
        other => c_kids(other)
            .iter()
            .all(|k| is_closed_code(k, locals, slots, codes)),
    }
}
#[derive(Clone)]
enum CVal {
    Int(i64),
    Rec(usize, Rc<[CVal]>),
}
fn c_int(v: CVal) -> i64 {
    match v {
        CVal::Int(k) => k,
        CVal::Rec(..) => panic!("integer expected"),
    }
}
struct Frame {
    locals: Vec<(Name, CVal)>,
    me: Option<CVal>,
}
impl Closed {
    /// A tail call replaces the current frame instead of recursing, so a CPS input runs without growing the stack here too.
    fn eval(&self, entry: &C, mut fr: Frame) -> CVal {
        let mut code: Option<Rc<C>> = None; // the code block being run, once a call has left `entry`
        loop {
            let current = code.clone();
            let mut term: &C = current.as_deref().unwrap_or(entry);
            loop {
                match term {
                    C::Let(x, d, b) => {
                        let v = self.value(d, &fr);
                        fr.locals.push((x.clone(), v));
                        term = b;
                    }
                    C::If(c, t, f) => term = if c_int(self.value(c, &fr)) != 0 { t } else { f },
                    C::Halt(a) => return self.value(a, &fr),
                    C::Call(f, a) => {
                        let fv = self.value(f, &fr);
                        let args: Vec<CVal> = a.iter().map(|x| self.value(x, &fr)).collect();
                        let CVal::Rec(label, _) = &fv else {
                            panic!("calling a number")
                        };
                        let block = &self.codes[*label];
                        assert_eq!(block.params.len(), args.len(), "arity mismatch");
                        code = Some(block.body.clone());
                        fr = Frame {
                            locals: block.params.iter().cloned().zip(args).collect(),
                            me: Some(fv),
                        };
                        break;
                    }
                    other => return self.value(other, &fr),
                }
            }
        }
    }
    /// Non-tail positions.
    fn value(&self, c: &C, fr: &Frame) -> CVal {
        match c {
            C::Int(k) => CVal::Int(*k),
            C::Local(x) => fr
                .locals
                .iter()
                .rev()
                .find(|(n, _)| n == x)
                .expect("local")
                .1
                .clone(),
            C::Env(i) => match &fr.me {
                Some(CVal::Rec(_, slots)) => slots[*i].clone(),
                _ => panic!("no closure record in scope"),
            },
            C::Itself => fr.me.clone().expect("inside a function"),
            C::Prim(o, a, b) => {
                CVal::Int(o.apply(c_int(self.value(a, fr)), c_int(self.value(b, fr))))
            }
            C::MakeClosure(l, a) => CVal::Rec(*l, a.iter().map(|x| self.value(x, fr)).collect()),
            tail => self.eval(
                tail,
                Frame {
                    locals: fr.locals.clone(),
                    me: fr.me.clone(),
                },
            ),
        }
    }
    pub(crate) fn run(&self) -> i64 {
        c_int(self.eval(
            &self.main,
            Frame {
                locals: vec![],
                me: None,
            },
        ))
    }
    pub(crate) fn size(&self) -> usize {
        c_size(&self.main)
            + self
                .codes
                .iter()
                .map(|c| c_size(&c.body) + c.params.len() + c.captured.len())
                .sum::<usize>()
    }
    pub(crate) fn check_closed(&self) -> bool {
        is_closed_code(&self.main, &mut vec![], 0, &self.codes)
            && self.codes.iter().all(|c| {
                is_closed_code(
                    &c.body,
                    &mut c.params.clone(),
                    c.captured.len(),
                    &self.codes,
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{Fresh, unique};
    use crate::parser::parse;

    #[test]
    fn every_code_block_is_closed_and_the_program_still_runs() {
        let p = unique(
            &parse("(let a 5 (let f (fn (x) (+ x a)) (f (f 1))))"),
            &Fresh::default(),
        );
        let c = close_program(&p);
        assert!(c.check_closed());
        assert_eq!(c.run(), 11);
    }
}
