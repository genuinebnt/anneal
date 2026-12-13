//! (a) CPS with a metacontinuation. The continuation `k` is a Rust closure that runs to the end of the current
//! handler; a linked list holds one frame per handler. `perform` cuts that list at the handling frame, and
//! resuming pushes the cut piece back. Everything is trampolined, so the host stack stays flat.

use std::rc::Rc;

use crate::syntax::{E, Handler, Name, T};
use crate::value::{
    Env, Obs, Val, World, append, bind_var, call_env, closure, cons, find, int, prim, render,
    unhandled, view,
};

type V = Val<Resumption>;
/// "What to do with a value", up to the end of the innermost handler.
type K = Rc<dyn Fn(V, Meta) -> Bounce>;
/// One frame per active handler, innermost first.
type Meta = Option<Rc<HFrame>>;
pub(crate) struct HFrame {
    handler: Rc<Handler>,
    env: Env<Resumption>,
    /// the continuation OUTSIDE this handler
    outer: K,
    next: Meta,
}
pub(crate) struct Resumption {
    /// innermost segment
    k: K,
    /// handler frames from innermost up to and including the one that caught the op
    frames: Vec<Rc<HFrame>>,
}
pub(crate) enum Bounce {
    Eval(T, Env<Resumption>, K, Meta),
    Return(K, V, Meta),
    Done(V),
    Fail(String),
}
/// The end of any segment: leave the innermost handler through its return clause, or finish.
fn segment_end() -> K {
    Rc::new(|v, meta: Meta| match meta {
        None => Bounce::Done(v),
        Some(f) => {
            let env = bind_var(&f.env, &f.handler.ret.0, v);
            Bounce::Eval(
                f.handler.ret.1.clone(),
                env,
                f.outer.clone(),
                f.next.clone(),
            )
        }
    })
}
/// Evaluate `e`, then continue with `f(value)`.
fn then(
    e: &T,
    env: &Env<Resumption>,
    meta: Meta,
    f: impl Fn(V, Meta) -> Bounce + 'static,
) -> Bounce {
    Bounce::Eval(e.clone(), env.clone(), Rc::new(f), meta)
}
fn or_fail<A>(r: Result<A, String>, f: impl FnOnce(A) -> Bounce) -> Bounce {
    match r {
        Ok(a) => f(a),
        Err(e) => Bounce::Fail(e),
    }
}
fn apply(f: V, a: V, k: K, meta: Meta) -> Bounce {
    match f {
        Val::Fun(c) => Bounce::Eval(c.body.clone(), call_env(&c, a), k, meta),
        Val::Resume(r) => {
            // rebuild: the catching handler now returns to the CALLER of the continuation, then the inner handlers go back on top
            let (last, inner) = r.frames.split_last().expect("at least the catching frame");
            let mut m = Some(Rc::new(HFrame {
                handler: last.handler.clone(),
                env: last.env.clone(),
                outer: k,
                next: meta,
            }));
            for f in inner.iter().rev() {
                m = Some(Rc::new(HFrame {
                    handler: f.handler.clone(),
                    env: f.env.clone(),
                    outer: f.outer.clone(),
                    next: m,
                }));
            }
            Bounce::Return(r.k.clone(), a, m)
        }
        _ => Bounce::Fail("type error: calling a non-function".into()),
    }
}
fn perform(op: &Name, arg: V, k: K, meta: Meta) -> Bounce {
    let mut frames = vec![];
    let mut cur = meta;
    while let Some(f) = cur {
        frames.push(f.clone());
        if let Some(c) = f.handler.clause(op) {
            let resume = Val::Resume(Rc::new(Resumption { k, frames }));
            let env = bind_var(&bind_var(&f.env, &c.param, arg), &c.k, resume);
            return Bounce::Eval(c.body.clone(), env, f.outer.clone(), f.next.clone());
        }
        cur = f.next.clone();
    }
    Bounce::Fail(unhandled(op))
}
fn step(e: &E, env: Env<Resumption>, k: K, meta: Meta, w: &Rc<World>) -> Bounce {
    let ret = |v: V, k: K, meta| Bounce::Return(k, v, meta);
    match e {
        E::Int(n) => ret(Val::Int(*n), k, meta),
        E::Nil => ret(Val::Nil, k, meta),
        E::Var(x) => or_fail(find(&env, x), |v| ret(v, k, meta)),
        E::Fn(x, b) => ret(closure(None, x, b, &env), k, meta),
        E::Rec(f, x, b, rest) => {
            let env = bind_var(&env, f, closure(Some(f), x, b, &env));
            Bounce::Eval(rest.clone(), env, k, meta)
        }
        E::Prim(o, a, b) => {
            let (o, b, env2) = (*o, b.clone(), env.clone());
            then(a, &env, meta, move |va, m| {
                let k = k.clone();
                then(&b, &env2, m, move |vb, m| {
                    or_fail(prim(o, &va, &vb), |v| Bounce::Return(k.clone(), v, m))
                })
            })
        }
        E::Cons(a, b) | E::Append(a, b) => {
            let (is_cons, b, env2) = (matches!(e, E::Cons(..)), b.clone(), env.clone());
            then(a, &env, meta, move |va, m| {
                let k = k.clone();
                then(&b, &env2, m, move |vb, m| {
                    let joined = if is_cons {
                        Ok(cons(va.clone(), vb))
                    } else {
                        append(&va, vb)
                    };
                    or_fail(joined, |v| Bounce::Return(k.clone(), v, m))
                })
            })
        }
        E::If(c, t, f) => {
            let (t, f, env2) = (t.clone(), f.clone(), env.clone());
            then(c, &env, meta, move |v, m| {
                or_fail(int(&v), |n| {
                    Bounce::Eval(
                        if n != 0 { t.clone() } else { f.clone() },
                        env2.clone(),
                        k.clone(),
                        m,
                    )
                })
            })
        }
        E::App(f, a) => {
            let (a, env2) = (a.clone(), env.clone());
            then(f, &env, meta, move |fv, m| {
                let k = k.clone();
                then(&a, &env2, m, move |av, m| {
                    apply(fv.clone(), av, k.clone(), m)
                })
            })
        }
        E::Let(x, d, b) => {
            let (x, b, env2) = (x.clone(), b.clone(), env.clone());
            then(d, &env, meta, move |v, m| {
                Bounce::Eval(b.clone(), bind_var(&env2, &x, v), k.clone(), m)
            })
        }
        E::Match(l, nil, h, t, other) => {
            let (nil, h, t, other, env2) = (
                nil.clone(),
                h.clone(),
                t.clone(),
                other.clone(),
                env.clone(),
            );
            then(l, &env, meta, move |v, m| {
                or_fail(view(&v), |list| match list {
                    None => Bounce::Eval(nil.clone(), env2.clone(), k.clone(), m),
                    Some((hv, tv)) => Bounce::Eval(
                        other.clone(),
                        bind_var(&bind_var(&env2, &h, hv), &t, tv),
                        k.clone(),
                        m,
                    ),
                })
            })
        }
        E::Print(a) => {
            let w = w.clone();
            then(a, &env, meta, move |v, m| {
                w.print(&v);
                Bounce::Return(k.clone(), v, m)
            })
        }
        E::Perform(op, a) => {
            let (op, w) = (op.clone(), w.clone());
            then(a, &env, meta, move |v, m| {
                or_fail(w.count_perform(), |()| perform(&op, v, k.clone(), m))
            })
        }
        E::Handle(body, h) => {
            let frame = Rc::new(HFrame {
                handler: h.clone(),
                env: env.clone(),
                outer: k,
                next: meta,
            });
            Bounce::Eval(body.clone(), env, segment_end(), Some(frame))
        }
    }
}
pub fn run(program: &T) -> Obs {
    let w = Rc::new(World::default());
    let mut next = Bounce::Eval(program.clone(), None, segment_end(), None);
    let result = loop {
        next = match next {
            Bounce::Eval(e, env, k, meta) => step(&e, env, k, meta, &w),
            Bounce::Return(k, v, meta) => k(v, meta),
            Bounce::Done(v) => break Ok(render(&v)),
            Bounce::Fail(e) => break Err(e),
        };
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
    fn an_exception_handler_drops_the_continuation() {
        let o = run(&parse(
            "(handle (+ 1 (perform raise 40)) (return x x) (raise m k (+ m 100)))",
        ));
        assert_eq!(o.result, Ok("140".to_string()));
        assert_eq!(o.performs, 1);
    }

    #[test]
    fn a_long_loop_does_not_grow_the_host_stack() {
        // 100000 nested calls: fine on the default test thread because everything is trampolined
        let o = run(&parse(
            "(rec go n (if (< n 1) 0 (+ 1 (go (- n 1)))) (go 100000))",
        ));
        assert_eq!(o.result, Ok("100000".to_string()));
    }
}
