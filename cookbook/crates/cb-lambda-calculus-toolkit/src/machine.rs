//! Call-by-name vs call-by-need: a Krivine-style environment machine on de Bruijn terms. By need, a forced thunk is
//! overwritten by its value, so an argument used twice is evaluated once.

use std::cell::RefCell;
use std::rc::Rc;

use crate::debruijn::{D, db, shift};
use crate::named::T;

// ------------------------------------------------------------------ call-by-name vs call-by-need: a Krivine machine on de Bruijn terms
type Env = Option<Rc<Node>>;
struct Node {
    head: Rc<Thunk>,
    tail: Env,
}
enum St {
    Delayed(D, Env),
    Done(D, Env),
}
struct Thunk(RefCell<St>);
#[derive(Default)]
pub(crate) struct Counters {
    pub(crate) betas: usize,
    pub(crate) forces: usize, // how many times a delayed argument was actually evaluated
    fuel: usize,
}
fn lookup(env: &Env, i: usize) -> Rc<Thunk> {
    let mut cur = env;
    for _ in 0..i {
        cur = &cur.as_ref().expect("closed term").tail;
    }
    cur.as_ref().expect("closed term").head.clone()
}
/// Evaluate to weak head normal form: a lambda closure. With `need`, a forced thunk is overwritten by its value.
fn eval(mut t: D, mut env: Env, need: bool, c: &mut Counters) -> Option<(D, Env)> {
    let mut stack: Vec<Rc<Thunk>> = vec![];
    loop {
        match t {
            D::A(f, a) => {
                stack.push(Rc::new(Thunk(RefCell::new(St::Delayed(*a, env.clone())))));
                t = *f;
            }
            D::L(b) => match stack.pop() {
                None => return Some((D::L(b), env)),
                Some(arg) => {
                    c.betas += 1;
                    if c.betas > c.fuel {
                        return None;
                    }
                    env = Some(Rc::new(Node {
                        head: arg,
                        tail: env,
                    }));
                    t = *b;
                }
            },
            D::V(i) => {
                let th = lookup(&env, i);
                let cached = match &*th.0.borrow() {
                    St::Done(t2, e2) => Some((t2.clone(), e2.clone())),
                    St::Delayed(..) => None,
                };
                let (t2, e2) = match cached {
                    Some(v) => v,
                    None => {
                        c.forces += 1;
                        let (dt, de) = match &*th.0.borrow() {
                            St::Delayed(t2, e2) => (t2.clone(), e2.clone()),
                            St::Done(..) => unreachable!(),
                        };
                        let v = eval(dt, de, need, c)?;
                        if need {
                            *th.0.borrow_mut() = St::Done(v.0.clone(), v.1.clone());
                        }
                        v
                    }
                };
                t = t2;
                env = e2;
            }
        }
    }
}
/// Substitute closures back into a term (no evaluation): beta-equal to the original, used to compare machines to the reducer.
fn readback(t: &D, env: &Env, depth: usize) -> D {
    match t {
        D::V(i) if *i < depth => D::V(*i),
        D::V(i) => {
            let th = lookup(env, i - depth);
            let (t2, e2) = match &*th.0.borrow() {
                St::Delayed(t2, e2) | St::Done(t2, e2) => (t2.clone(), e2.clone()),
            };
            shift(&readback(&t2, &e2, 0), 0, depth as isize)
        }
        D::L(b) => D::L(Box::new(readback(b, env, depth + 1))),
        D::A(f, a) => D::A(
            Box::new(readback(f, env, depth)),
            Box::new(readback(a, env, depth)),
        ),
    }
}
/// WHNF of a closed term by name or by need; returns (readback term, counters).
pub(crate) fn whnf_machine(t: &T, need: bool, fuel: usize) -> Option<(D, Counters)> {
    let mut c = Counters {
        fuel,
        ..Default::default()
    };
    let d = db(t);
    let (t2, e2) = eval(d, None, need, &mut c)?;
    Some((readback(&t2, &e2, 0), c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::pt;

    #[test]
    fn by_need_evaluates_a_shared_argument_once() {
        // x is used three times, and its argument takes a beta step to evaluate. By name that step is taken each
        // time x is used; by need only the first time.
        let t = pt(r"(\x. x x x) ((\a. a) (\b. b))");
        let (_, name) = whnf_machine(&t, false, 1000).unwrap();
        let (_, need) = whnf_machine(&t, true, 1000).unwrap();
        assert!(need.betas < name.betas, "{} vs {}", need.betas, name.betas);
        assert!(
            need.forces < name.forces,
            "{} vs {}",
            need.forces,
            name.forces
        );
    }

    #[test]
    fn weak_head_normal_form_stops_at_a_lambda() {
        let (d, c) = whnf_machine(&pt(r"\x. (\y. y) x"), true, 10).unwrap();
        assert_eq!(c.betas, 0);
        assert_eq!(d, db(&pt(r"\x. (\y. y) x")));
    }
}
