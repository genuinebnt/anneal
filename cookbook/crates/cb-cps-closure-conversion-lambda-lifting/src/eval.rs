//! The reference interpreter (big-step, over `Rc` environment chains) and the TRAMPOLINE: a tail call is returned to
//! a driver loop as a value instead of growing the stack. A meter records the evaluator's own recursion depth.

use std::rc::Rc;

use crate::lang::{E, Name, kids};

#[derive(Clone)]
pub(crate) enum Val {
    Int(i64),
    Clos(Rc<Closure>),
}
pub(crate) struct Closure {
    /// set for `letrec`: the closure binds its own name when entered
    rec: Option<Name>,
    params: Vec<Name>,
    body: Rc<E>,
    env: Env,
}
/// A persistent linked list: closures share tails instead of copying environments.
pub(crate) type Env = Option<Rc<Binding>>;
pub(crate) struct Binding {
    name: Name,
    value: Val,
    next: Env,
}
pub(crate) fn extend(env: &Env, n: Name, v: Val) -> Env {
    Some(Rc::new(Binding {
        name: n,
        value: v,
        next: env.clone(),
    }))
}
pub(crate) fn find(env: &Env, n: &str) -> Val {
    let mut cur = env;
    while let Some(node) = cur {
        if &*node.name == n {
            return node.value.clone();
        }
        cur = &node.next;
    }
    panic!("unbound variable {n}")
}
pub(crate) fn int(v: &Val) -> i64 {
    match v {
        Val::Int(k) => *k,
        Val::Clos(_) => panic!("integer expected"),
    }
}
pub(crate) fn enter(f: &Val, args: Vec<Val>) -> (Rc<E>, Env) {
    let Val::Clos(c) = f else {
        panic!("calling a number")
    };
    assert_eq!(c.params.len(), args.len(), "arity mismatch");
    let mut env = c.env.clone();
    if let Some(me) = &c.rec {
        env = extend(&env, me.clone(), f.clone());
    }
    for (p, a) in c.params.iter().zip(args) {
        env = extend(&env, p.clone(), a);
    }
    (c.body.clone(), env)
}
#[derive(Default)]
pub(crate) struct Meter {
    depth: usize,
    pub(crate) max_depth: usize,
    calls: usize,
}
impl Meter {
    fn down<T>(&mut self, f: impl FnOnce(&mut Meter) -> T) -> T {
        self.depth += 1;
        self.max_depth = self.max_depth.max(self.depth);
        let r = f(self);
        self.depth -= 1;
        r
    }
}
pub(crate) fn closure(rec: Option<&Name>, params: &[Name], body: &Rc<E>, env: &Env) -> Val {
    Val::Clos(Rc::new(Closure {
        rec: rec.cloned(),
        params: params.to_vec(),
        body: body.clone(),
        env: env.clone(),
    }))
}
/// The textbook big-step interpreter: the definition of the language. Every call uses the host stack.
pub(crate) fn eval(e: &E, env: &Env, m: &mut Meter) -> Val {
    m.down(|m| match e {
        E::Int(k) => Val::Int(*k),
        E::Var(x) => find(env, x),
        E::Prim(o, a, b) => {
            let (x, y) = (int(&eval(a, env, m)), int(&eval(b, env, m)));
            Val::Int(o.apply(x, y))
        }
        E::If(c, t, f) => {
            let b = int(&eval(c, env, m)) != 0;
            eval(if b { t } else { f }, env, m)
        }
        E::Lam(ps, b) => closure(None, ps, b, env),
        E::App(f, a) => {
            let fv = eval(f, env, m);
            let args = a.iter().map(|x| eval(x, env, m)).collect();
            let (body, env2) = enter(&fv, args);
            m.calls += 1;
            eval(&body, &env2, m)
        }
        E::Let(x, d, b) => {
            let v = eval(d, env, m);
            eval(b, &extend(env, x.clone(), v), m)
        }
        E::LetRec(f, ps, fb, rest) => eval(
            rest,
            &extend(env, f.clone(), closure(Some(f), ps, fb, env)),
            m,
        ),
        E::Halt(a) => eval(a, env, m),
    })
}
/// What a non-recursive step of the trampolined interpreter produces.
enum Bounce {
    Done(Val),
    TailCall(Val, Vec<Val>),
}
/// Evaluate in TAIL position: a call is not performed, it is handed back to the driver.
fn eval_tail(e: &E, env: &Env, m: &mut Meter) -> Bounce {
    match e {
        E::App(f, a) => {
            let fv = eval_tr(f, env, m);
            Bounce::TailCall(fv, a.iter().map(|x| eval_tr(x, env, m)).collect())
        }
        E::If(c, t, f) => {
            let b = int(&eval_tr(c, env, m)) != 0;
            eval_tail(if b { t } else { f }, env, m)
        }
        E::Let(x, d, b) => {
            let v = eval_tr(d, env, m);
            eval_tail(b, &extend(env, x.clone(), v), m)
        }
        E::LetRec(f, ps, fb, rest) => eval_tail(
            rest,
            &extend(env, f.clone(), closure(Some(f), ps, fb, env)),
            m,
        ),
        other => Bounce::Done(eval_tr(other, env, m)),
    }
}
/// Evaluate to a value: the trampoline loop. Only NON-tail subexpressions recurse.
pub(crate) fn eval_tr(e: &E, env: &Env, m: &mut Meter) -> Val {
    m.down(|m| match e {
        E::Int(k) => Val::Int(*k),
        E::Var(x) => find(env, x),
        E::Prim(o, a, b) => {
            let (x, y) = (int(&eval_tr(a, env, m)), int(&eval_tr(b, env, m)));
            Val::Int(o.apply(x, y))
        }
        E::Lam(ps, b) => closure(None, ps, b, env),
        E::Halt(a) => eval_tr(a, env, m),
        other => {
            let mut step = eval_tail(other, env, m);
            loop {
                match step {
                    Bounce::Done(v) => return v,
                    Bounce::TailCall(f, args) => {
                        m.calls += 1;
                        let (body, env2) = enter(&f, args);
                        step = eval_tail(&body, &env2, m);
                    }
                }
            }
        }
    })
}
/// (tail calls, non-tail calls), a purely syntactic property.
pub(crate) fn count_calls(e: &E, tail: bool, acc: &mut (usize, usize)) {
    match e {
        E::App(f, a) => {
            if tail {
                acc.0 += 1
            } else {
                acc.1 += 1
            }
            count_calls(f, false, acc);
            a.iter().for_each(|x| count_calls(x, false, acc));
        }
        E::If(c, t, f) => {
            count_calls(c, false, acc);
            count_calls(t, tail, acc);
            count_calls(f, tail, acc);
        }
        E::Let(_, d, b) => {
            count_calls(d, false, acc);
            count_calls(b, tail, acc);
        }
        E::LetRec(_, _, fb, rest) => {
            count_calls(fb, true, acc);
            count_calls(rest, tail, acc);
        }
        E::Lam(_, b) => count_calls(b, true, acc),
        other => kids(other).iter().for_each(|k| count_calls(k, false, acc)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn both_machines_compute_the_same_number() {
        let p =
            parse("(let a 3 (letrec sum (n) (if (< n 1) 0 (+ (* a n) (sum (- n 1)))) (sum 4)))");
        assert_eq!(int(&eval(&p, &None, &mut Meter::default())), 30);
        assert_eq!(int(&eval_tr(&p, &None, &mut Meter::default())), 30);
    }

    #[test]
    fn the_trampoline_runs_a_tail_loop_in_constant_depth() {
        let p = parse("(letrec go (n acc) (if (< n 1) acc (go (- n 1) (+ acc n))) (go 500 0))");
        let (mut plain, mut tramp) = (Meter::default(), Meter::default());
        assert_eq!(int(&eval(&p, &None, &mut plain)), 125_250);
        assert_eq!(int(&eval_tr(&p, &None, &mut tramp)), 125_250);
        assert!(plain.max_depth > 500 && tramp.max_depth <= 4);
    }

    #[test]
    fn a_call_under_an_operator_is_not_a_tail_call() {
        let mut calls = (0, 0);
        count_calls(
            &parse("(letrec sum (n) (if (< n 1) 0 (+ n (sum (- n 1)))) (sum 1))"),
            true,
            &mut calls,
        );
        assert_eq!(calls, (1, 1));
    }
}
