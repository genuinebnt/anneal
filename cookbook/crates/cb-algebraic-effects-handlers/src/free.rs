//! (b) The free monad. Evaluation returns DATA: `Pure(v)` or `Op(name, arg, rest)`. `bind` appends to `rest`, and a
//! handler is a fold over this tree. The shortest of the three, but it recurses on the host stack.

use std::rc::Rc;

use crate::syntax::{E, Handler, Name, T};
use crate::value::{
    Env, Obs, Val, World, append, bind_var, call_env, closure, cons, find, int, prim, render,
    unhandled, view,
};

type V = Val<Resumption>;
type Rest = Rc<dyn Fn(V) -> Comp>;
pub(crate) struct Resumption(Rest);
/// A computation as data: finished, or asking for an operation with the rest of itself as a function.
pub(crate) enum Comp {
    Pure(V),
    Op(Name, V, Rest),
    Fail(String),
}
use Comp::{Fail, Pure};
fn bind(c: Comp, f: Rc<dyn Fn(V) -> Comp>) -> Comp {
    match c {
        Pure(v) => f(v),
        Fail(e) => Fail(e),
        Comp::Op(op, arg, rest) => Comp::Op(op, arg, Rc::new(move |x| bind(rest(x), f.clone()))),
    }
}
fn and_then(c: Comp, f: impl Fn(V) -> Comp + 'static) -> Comp {
    bind(c, Rc::new(f))
}
fn lift(r: Result<V, String>) -> Comp {
    r.map_or_else(Fail, Pure)
}
/// A handler is a fold over the computation tree.
fn handle(c: Comp, h: Rc<Handler>, env: Env<Resumption>, w: Rc<World>) -> Comp {
    match c {
        Pure(v) => eval(&h.ret.1, &bind_var(&env, &h.ret.0, v), &w),
        Fail(e) => Fail(e),
        Comp::Op(op, arg, rest) => {
            // deep: the resumed computation is handled by the same handler again
            let again: Rest = {
                let (h, env, w) = (h.clone(), env.clone(), w.clone());
                Rc::new(move |x| handle(rest(x), h.clone(), env.clone(), w.clone()))
            };
            match h.clause(&op) {
                Some(cl) => {
                    let resume = Val::Resume(Rc::new(Resumption(again)));
                    eval(
                        &cl.body,
                        &bind_var(&bind_var(&env, &cl.param, arg), &cl.k, resume),
                        &w,
                    )
                }
                None => Comp::Op(op, arg, again),
            }
        }
    }
}
fn apply(f: V, a: V, w: &Rc<World>) -> Comp {
    match f {
        Val::Fun(c) => eval(&c.body, &call_env(&c, a), w),
        Val::Resume(r) => (r.0)(a),
        _ => Fail("type error: calling a non-function".into()),
    }
}
/// Evaluate `a`, then `b`, then combine.
fn two(
    a: &T,
    b: &T,
    env: &Env<Resumption>,
    w: &Rc<World>,
    f: impl Fn(&V, V, &Rc<World>) -> Comp + 'static,
) -> Comp {
    let (b, env2, w2, f) = (b.clone(), env.clone(), w.clone(), Rc::new(f));
    and_then(eval(a, env, w), move |va| {
        let (f, w3) = (f.clone(), w2.clone());
        and_then(eval(&b, &env2, &w2), move |vb| f(&va, vb, &w3))
    })
}
fn eval(e: &E, env: &Env<Resumption>, w: &Rc<World>) -> Comp {
    let (env2, w2) = (env.clone(), w.clone());
    match e {
        E::Int(n) => Pure(Val::Int(*n)),
        E::Nil => Pure(Val::Nil),
        E::Var(x) => lift(find(env, x)),
        E::Fn(x, b) => Pure(closure(None, x, b, env)),
        E::Rec(f, x, b, rest) => eval(rest, &bind_var(env, f, closure(Some(f), x, b, env)), w),
        E::Prim(o, a, b) => {
            let o = *o;
            two(a, b, env, w, move |x, y, _| lift(prim(o, x, &y)))
        }
        E::Cons(a, b) => two(a, b, env, w, |x, y, _| Pure(cons(x.clone(), y))),
        E::Append(a, b) => two(a, b, env, w, |x, y, _| lift(append(x, y))),
        E::App(f, a) => two(f, a, env, w, |f, a, w| apply(f.clone(), a, w)),
        E::If(c, t, f) => {
            let (t, f) = (t.clone(), f.clone());
            and_then(eval(c, env, w), move |v| match int(&v) {
                Ok(n) => eval(if n != 0 { &t } else { &f }, &env2, &w2),
                Err(e) => Fail(e),
            })
        }
        E::Let(x, d, b) => {
            let (x, b) = (x.clone(), b.clone());
            and_then(eval(d, env, w), move |v| {
                eval(&b, &bind_var(&env2, &x, v), &w2)
            })
        }
        E::Match(l, nil, h, t, other) => {
            let (nil, h, t, other) = (nil.clone(), h.clone(), t.clone(), other.clone());
            and_then(eval(l, env, w), move |v| match view(&v) {
                Ok(None) => eval(&nil, &env2, &w2),
                Ok(Some((hv, tv))) => {
                    eval(&other, &bind_var(&bind_var(&env2, &h, hv), &t, tv), &w2)
                }
                Err(e) => Fail(e),
            })
        }
        E::Print(a) => and_then(eval(a, env, w), move |v| {
            w2.print(&v);
            Pure(v)
        }),
        E::Perform(op, a) => {
            let op = op.clone();
            and_then(eval(a, env, w), move |v| match w2.count_perform() {
                Ok(()) => Comp::Op(op.clone(), v, Rc::new(Pure)),
                Err(e) => Fail(e),
            })
        }
        E::Handle(body, h) => handle(eval(body, env, w), h.clone(), env2, w2),
    }
}
pub fn run(program: &T) -> Obs {
    let w = Rc::new(World::default());
    let result = match eval(program, &None, &w) {
        Pure(v) => Ok(render(&v)),
        Fail(e) => Err(e),
        Comp::Op(op, ..) => Err(unhandled(&op)),
    };
    Obs {
        result,
        log: w.log.take(),
        performs: w.performs.get(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    #[test]
    fn a_handler_is_a_fold_over_the_computation() {
        // a generator handler that collects every yield into a list
        let src = "(handle (let _ (perform yield 1) (let _ (perform yield 2) 0)) (return x nil) (yield v k (cons v (k 0))))";
        assert_eq!(run(&parse(src)).result, Ok("[1 2]".to_string()));
    }

    #[test]
    fn an_unhandled_operation_is_an_error() {
        assert_eq!(
            run(&parse("(perform boom 0)")).result,
            Err("unhandled effect boom".to_string())
        );
    }
}
