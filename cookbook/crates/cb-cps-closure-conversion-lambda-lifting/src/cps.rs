//! Stage 2, CPS: every function takes an extra continuation `k`, and every call is a tail call. PLOTKIN's transform
//! is the textbook one and adds administrative redexes; the ONE-PASS transform of Danvy and Filinski applies the
//! continuation at compile time and adds none. `run_cps` runs the result on a machine without a stack.

use std::rc::Rc;

use crate::anf::Cont;
use crate::eval::{Env, Val, closure, enter, extend, find, int};
use crate::lang::{E, Name, app, if_, kids, lam, let_, prim, show, var};
use crate::names::Fresh;

/// Plotkin: [[e]] is a function that takes the continuation.
fn plotkin(e: &E, fresh: &Fresh) -> E {
    let k = fresh.name("k");
    let kv = var(&k);
    // `[[e]] (fn (v) body(v))`
    let then = |e: &E, body: &dyn Fn(E) -> E| {
        let v = fresh.name("v");
        app(plotkin(e, fresh), vec![lam(vec![v.clone()], body(var(&v)))])
    };
    let body = match e {
        E::Int(_) | E::Var(_) => app(kv, vec![e.clone()]),
        E::Lam(ps, b) => {
            let k2 = fresh.name("k");
            let ps2 = [ps.clone(), vec![k2.clone()]].concat();
            app(kv, vec![lam(ps2, app(plotkin(b, fresh), vec![var(&k2)]))])
        }
        E::Prim(o, a, b) => then(a, &|x| {
            then(b, &|y| app(kv.clone(), vec![prim(*o, x.clone(), y)]))
        }),
        E::If(c, t, f) => then(c, &|v| {
            if_(
                v,
                app(plotkin(t, fresh), vec![kv.clone()]),
                app(plotkin(f, fresh), vec![kv.clone()]),
            )
        }),
        E::App(f, args) => {
            fn go(rest: &[E], done: &[E], f: &E, k: &E, fresh: &Fresh) -> E {
                match rest.split_first() {
                    None => app(f.clone(), [done.to_vec(), vec![k.clone()]].concat()),
                    Some((a, rest)) => {
                        let v = fresh.name("a");
                        app(
                            plotkin(a, fresh),
                            vec![lam(
                                vec![v.clone()],
                                go(rest, &[done.to_vec(), vec![var(&v)]].concat(), f, k, fresh),
                            )],
                        )
                    }
                }
            }
            then(f, &|fv| go(args, &[], &fv, &kv, fresh))
        }
        E::Let(x, d, b) => then(d, &|v| {
            let_(x.clone(), v, app(plotkin(b, fresh), vec![kv.clone()]))
        }),
        E::LetRec(f, ps, fb, rest) => {
            let k2 = fresh.name("k");
            let ps2 = [ps.clone(), vec![k2.clone()]].concat();
            E::LetRec(
                f.clone(),
                ps2,
                Rc::new(app(plotkin(fb, fresh), vec![var(&k2)])),
                Box::new(app(plotkin(rest, fresh), vec![kv])),
            )
        }
        E::Halt(_) => unreachable!("halt is not a source construct"),
    };
    lam(vec![k], body)
}
pub(crate) fn plotkin_program(e: &E, fresh: &Fresh) -> E {
    let r = fresh.name("r");
    app(
        plotkin(e, fresh),
        vec![lam(vec![r.clone()], E::Halt(Box::new(var(&r))))],
    )
}
/// Danvy-Filinski, "value context": `kappa` is a compile-time continuation that builds the code which consumes the (trivial) value.
fn cps<'a>(e: &'a E, fresh: &'a Fresh, kappa: Cont<'a>) -> E {
    match e {
        E::Int(_) | E::Var(_) => kappa(e.clone()),
        E::Lam(ps, b) => kappa(cps_lambda(ps, b, fresh)),
        E::Prim(o, a, b) => cps(
            a,
            fresh,
            Box::new(move |a| cps(b, fresh, Box::new(move |b| kappa(prim(*o, a, b))))),
        ),
        E::App(f, args) => cps(
            f,
            fresh,
            Box::new(move |f| {
                cps_all(
                    args,
                    vec![],
                    fresh,
                    Box::new(move |mut a| {
                        // the call needs a real continuation: turn the compile-time one into a lambda
                        let x = fresh.name("x");
                        a.push(lam(vec![x.clone()], kappa(var(&x))));
                        app(f, a)
                    }),
                )
            }),
        ),
        E::If(c, t, f) => cps(
            c,
            fresh,
            Box::new(move |c| {
                // both branches need the continuation: bind it once (a join point) instead of copying its code
                let (j, x) = (fresh.name("j"), fresh.name("x"));
                let join = lam(vec![x.clone()], kappa(var(&x)));
                let_(
                    j.clone(),
                    join,
                    if_(c, cps_tail(t, j.clone(), fresh), cps_tail(f, j, fresh)),
                )
            }),
        ),
        E::Let(x, d, b) => cps(
            d,
            fresh,
            Box::new(move |d| let_(x.clone(), d, cps(b, fresh, kappa))),
        ),
        E::LetRec(f, ps, fb, rest) => cps_letrec(f, ps, fb, cps(rest, fresh, kappa), fresh),
        E::Halt(_) => unreachable!("halt is not a source construct"),
    }
}
/// "Tail context": the continuation is already a run-time variable `k`, so calls pass it on unchanged (no `(fn (x) (k x))`).
fn cps_tail(e: &E, k: Name, fresh: &Fresh) -> E {
    match e {
        E::App(f, args) => cps(
            f,
            fresh,
            Box::new(move |f| {
                cps_all(
                    args,
                    vec![],
                    fresh,
                    Box::new(move |mut a| {
                        a.push(E::Var(k));
                        app(f, a)
                    }),
                )
            }),
        ),
        E::If(c, t, f) => cps(
            c,
            fresh,
            Box::new(move |c| if_(c, cps_tail(t, k.clone(), fresh), cps_tail(f, k, fresh))),
        ),
        E::Let(x, d, b) => cps(
            d,
            fresh,
            Box::new(move |d| let_(x.clone(), d, cps_tail(b, k, fresh))),
        ),
        E::LetRec(f, ps, fb, rest) => cps_letrec(f, ps, fb, cps_tail(rest, k, fresh), fresh),
        other => cps(other, fresh, Box::new(move |v| app(E::Var(k), vec![v]))),
    }
}
fn cps_lambda(ps: &[Name], b: &E, fresh: &Fresh) -> E {
    let k = fresh.name("k");
    lam(
        [ps.to_vec(), vec![k.clone()]].concat(),
        cps_tail(b, k, fresh),
    )
}
fn cps_letrec(f: &Name, ps: &[Name], fb: &E, rest: E, fresh: &Fresh) -> E {
    let E::Lam(ps2, body) = cps_lambda(ps, fb, fresh) else {
        unreachable!()
    };
    E::LetRec(f.clone(), ps2, body, Box::new(rest))
}
fn cps_all<'a>(
    rest: &'a [E],
    mut done: Vec<E>,
    fresh: &'a Fresh,
    k: Box<dyn FnOnce(Vec<E>) -> E + 'a>,
) -> E {
    match rest.split_first() {
        None => k(done),
        Some((first, rest)) => cps(
            first,
            fresh,
            Box::new(move |a| {
                done.push(a);
                cps_all(rest, done, fresh, k)
            }),
        ),
    }
}
pub(crate) fn cps_program(e: &E, fresh: &Fresh) -> E {
    cps(e, fresh, Box::new(|v| E::Halt(Box::new(v))))
}
/// Trivial: evaluating it cannot call anything.
fn trivial(e: &E) -> bool {
    match e {
        E::Int(_) | E::Var(_) => true,
        E::Prim(_, a, b) => trivial(a) && trivial(b),
        E::Lam(_, b) => is_cps(b),
        _ => false,
    }
}
/// The tail-form predicate: all arguments are trivial, and nothing happens after a call.
pub(crate) fn is_cps(e: &E) -> bool {
    match e {
        E::App(f, a) => trivial(f) && a.iter().all(trivial),
        E::If(c, t, f) => trivial(c) && is_cps(t) && is_cps(f),
        E::Let(_, d, b) => trivial(d) && is_cps(b),
        E::LetRec(_, _, fb, rest) => is_cps(fb) && is_cps(rest),
        E::Halt(a) => trivial(a),
        _ => false,
    }
}
pub(crate) fn redexes(e: &E) -> usize {
    usize::from(matches!(e, E::App(f, _) if matches!(**f, E::Lam(..))))
        + kids(e).iter().map(|k| redexes(k)).sum::<usize>()
}
/// Redexes of the SOURCE program, including those hidden behind a binding: in `((let x 1 (fn (y) y)) 2)` the function is a lambda once the
/// transform has hoisted the `let` outwards.
pub(crate) fn source_redexes(e: &E) -> usize {
    fn yields_lambda(f: &E) -> bool {
        match f {
            E::Lam(..) => true,
            E::Let(_, _, body) => yields_lambda(body),
            E::LetRec(_, _, _, rest) => yields_lambda(rest),
            _ => false,
        }
    }
    usize::from(matches!(e, E::App(f, _) if yields_lambda(f)))
        + kids(e).iter().map(|k| source_redexes(k)).sum::<usize>()
}
/// The CPS machine: a LOOP. It never recurses to make a call because there is never anything to come back to.
pub(crate) fn run_cps(program: &E) -> (i64, usize) {
    fn value(e: &E, env: &Env) -> Val {
        match e {
            E::Int(k) => Val::Int(*k),
            E::Var(x) => find(env, x),
            E::Prim(o, a, b) => Val::Int(o.apply(int(&value(a, env)), int(&value(b, env)))),
            E::Lam(ps, b) => closure(None, ps, b, env),
            other => panic!("not trivial: {}", show(other)),
        }
    }
    let mut control = Rc::new(program.clone());
    let mut env: Env = None;
    let mut calls = 0;
    loop {
        let term = control.clone();
        let mut cur: &E = &term;
        // walk down the current body until the next transfer of control
        loop {
            match cur {
                E::Let(x, d, b) => {
                    env = extend(&env, x.clone(), value(d, &env));
                    cur = b;
                }
                E::LetRec(f, ps, fb, rest) => {
                    env = extend(&env, f.clone(), closure(Some(f), ps, fb, &env));
                    cur = rest;
                }
                E::If(c, t, f) => cur = if int(&value(c, &env)) != 0 { t } else { f },
                E::Halt(a) => return (int(&value(a, &env)), calls),
                E::App(f, a) => {
                    let fv = value(f, &env);
                    let args = a.iter().map(|x| value(x, &env)).collect();
                    (control, env) = enter(&fv, args);
                    calls += 1;
                    break;
                }
                other => panic!("not in tail form: {}", show(other)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::unique;
    use crate::parser::parse;

    #[test]
    fn the_one_pass_transform_adds_no_administrative_redex() {
        let fresh = Fresh::default();
        let u = unique(
            &parse("(let a 3 (letrec sum (n) (if (< n 1) 0 (+ (* a n) (sum (- n 1)))) (sum 4)))"),
            &fresh,
        );
        let (one, plot) = (cps_program(&u, &fresh), plotkin_program(&u, &fresh));
        assert!(is_cps(&one) && is_cps(&plot));
        assert_eq!(redexes(&one), source_redexes(&u));
        assert!(redexes(&plot) > redexes(&one));
    }

    #[test]
    fn the_cps_machine_needs_no_stack_and_gets_the_same_result() {
        let fresh = Fresh::default();
        let p = unique(
            &parse("(letrec sum (n) (if (< n 1) 0 (+ n (sum (- n 1)))) (sum 200))"),
            &fresh,
        );
        assert_eq!(run_cps(&cps_program(&p, &fresh)).0, 20_100);
    }
}
