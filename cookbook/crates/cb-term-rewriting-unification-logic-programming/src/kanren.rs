//! Section 4: miniKANREN, the microKanren core. A goal is a function from a state to a stream of states, and `disj`
//! INTERLEAVES the two streams, so the search is fair and relations run in any direction. Also the relations the
//! checks use: `appendo`, Peano `addo` and `mulo`, and `evalo`, a relational evaluator for program synthesis.

use std::rc::Rc;

use crate::terms::T::{F, V};
use crate::terms::{T, app, atom, cons, nil, vars_of};
use crate::unify::{Sub, subst1};

struct SNode {
    v: usize,
    t: T,
    next: KSub,
}
type KSub = Option<Rc<SNode>>;
#[derive(Clone)]
pub(crate) struct State {
    sub: KSub,
    next: usize,
}
pub(crate) enum Stream {
    Nil,
    Cons(State, Box<Stream>),
    Delay(Box<dyn FnOnce() -> Stream>),
}
type Goal = Rc<dyn Fn(State) -> Stream>;
fn kwalk(t: &T, s: &KSub) -> T {
    let mut t = t.clone();
    loop {
        let V(v) = &t else { return t };
        let v = *v;
        let mut cur = s;
        let mut found = None;
        while let Some(n) = cur {
            if n.v == v {
                found = Some(n.t.clone());
                break;
            }
            cur = &n.next;
        }
        match found {
            Some(x) => t = x,
            None => return t,
        }
    }
}
fn kocc(v: usize, t: &T, s: &KSub) -> bool {
    match kwalk(t, s) {
        V(w) => w == v,
        F(_, a) => a.iter().any(|x| kocc(v, x, s)),
    }
}
fn kunify(a: &T, b: &T, s: &KSub) -> Option<KSub> {
    let (a, b) = (kwalk(a, s), kwalk(b, s));
    match (a, b) {
        (V(x), V(y)) if x == y => Some(s.clone()),
        (V(x), t) | (t, V(x)) => {
            if kocc(x, &t, s) {
                None
            } else {
                Some(Some(Rc::new(SNode {
                    v: x,
                    t,
                    next: s.clone(),
                })))
            }
        }
        (F(f, xs), F(g, ys)) => {
            if f != g || xs.len() != ys.len() {
                return None;
            }
            let mut cur = s.clone();
            for (p, q) in xs.iter().zip(&ys) {
                cur = kunify(p, q, &cur)?;
            }
            Some(cur)
        }
    }
}
fn mplus(a: Stream, b: Stream) -> Stream {
    match a {
        Stream::Nil => b,
        Stream::Delay(f) => Stream::Delay(Box::new(move || mplus(b, f()))), // swap: this is the interleaving
        Stream::Cons(s, r) => Stream::Cons(s, Box::new(mplus(*r, b))),
    }
}
pub(crate) fn bind(a: Stream, g: Goal) -> Stream {
    match a {
        Stream::Nil => Stream::Nil,
        Stream::Delay(f) => Stream::Delay(Box::new(move || bind(f(), g))),
        Stream::Cons(s, r) => mplus(g(s), bind(*r, g)),
    }
}
pub(crate) fn eq(a: T, b: T) -> Goal {
    Rc::new(move |st: State| match kunify(&a, &b, &st.sub) {
        Some(s) => Stream::Cons(
            State {
                sub: s,
                next: st.next,
            },
            Box::new(Stream::Nil),
        ),
        None => Stream::Nil,
    })
}
pub(crate) fn conj(a: Goal, b: Goal) -> Goal {
    Rc::new(move |st| bind(a(st), b.clone()))
}
pub(crate) fn disj(a: Goal, b: Goal) -> Goal {
    Rc::new(move |st| mplus(a(st.clone()), b(st)))
}
pub(crate) fn all(gs: Vec<Goal>) -> Goal {
    gs.into_iter().rev().reduce(|acc, g| conj(g, acc)).unwrap()
}
pub(crate) fn fresh(f: impl Fn(T) -> Goal + 'static) -> Goal {
    Rc::new(move |st: State| {
        let v = V(st.next);
        f(v)(State {
            sub: st.sub,
            next: st.next + 1,
        })
    })
}
pub(crate) fn fresh2(f: impl Fn(T, T) -> Goal + 'static) -> Goal {
    let f = Rc::new(f);
    fresh(move |a| {
        let f = f.clone();
        fresh(move |b| f(a.clone(), b))
    })
}
fn fresh3(f: impl Fn(T, T, T) -> Goal + 'static) -> Goal {
    let f = Rc::new(f);
    fresh(move |a| {
        let f = f.clone();
        fresh2(move |b, c| f(a.clone(), b, c))
    })
}
/// Pause a recursive relation so that building the goal does not recurse forever ("snooze" in microKanren).
fn delay(f: impl Fn() -> Goal + 'static) -> Goal {
    Rc::new(move |st| {
        let g = f();
        Stream::Delay(Box::new(move || g(st)))
    })
}
fn walk_star(t: &T, s: &KSub) -> T {
    match kwalk(t, s) {
        F(f, a) => F(f, a.iter().map(|x| walk_star(x, s)).collect()),
        v => v,
    }
}
fn reify(q: &T, s: &KSub) -> T {
    let t = walk_star(q, s);
    let mut vs = vec![];
    vars_of(&t, &mut vs);
    let m: Sub = vs
        .iter()
        .enumerate()
        .map(|(i, v)| (*v, atom(&format!("_.{i}"))))
        .collect();
    subst1(&t, &m)
}
pub(crate) fn run(n: usize, f: impl Fn(T) -> Goal) -> Vec<T> {
    let q = V(0);
    let mut st = f(q.clone())(State { sub: None, next: 1 });
    let mut out = vec![];
    let mut pulls = 0u64;
    while out.len() < n {
        pulls += 1;
        assert!(pulls < 20_000_000, "search budget exceeded");
        match st {
            Stream::Nil => break,
            Stream::Delay(f) => st = f(),
            Stream::Cons(s, r) => {
                out.push(reify(&q, &s.sub));
                st = *r;
            }
        }
    }
    out
}
pub(crate) fn appendo(l: T, s: T, out: T) -> Goal {
    delay(move || {
        let (l1, s1, o1) = (l.clone(), s.clone(), out.clone());
        let base = conj(eq(l.clone(), nil()), eq(s.clone(), out.clone()));
        let step = fresh3(move |a, d, r| {
            all(vec![
                eq(l1.clone(), cons(a.clone(), d.clone())),
                eq(o1.clone(), cons(a, r.clone())),
                appendo(d, s1.clone(), r),
            ])
        });
        disj(base, step)
    })
}
pub(crate) fn z() -> T {
    atom("z")
}
fn sc(n: T) -> T {
    app("s", vec![n])
}
pub(crate) fn peano(n: usize) -> T {
    (0..n).fold(z(), |t, _| sc(t))
}
pub(crate) fn from_peano(t: &T) -> Option<usize> {
    match t {
        F(f, a) if f == "z" && a.is_empty() => Some(0),
        F(f, a) if f == "s" && a.len() == 1 => from_peano(&a[0]).map(|n| n + 1),
        _ => None,
    }
}
pub(crate) fn addo(n: T, m: T, k: T) -> Goal {
    delay(move || {
        let (n1, m1, k1) = (n.clone(), m.clone(), k.clone());
        let base = conj(eq(n.clone(), z()), eq(m.clone(), k.clone()));
        let step = fresh2(move |n2, k2| {
            all(vec![
                eq(n1.clone(), sc(n2.clone())),
                eq(k1.clone(), sc(k2.clone())),
                addo(n2, m1.clone(), k2),
            ])
        });
        disj(base, step)
    })
}
/// n * m = k. The `m = 0` case is its own clause so that running it backwards with k known terminates.
pub(crate) fn mulo(n: T, m: T, k: T) -> Goal {
    delay(move || {
        let (n1, m1, k1) = (n.clone(), m.clone(), k.clone());
        let (n2, m2, k2) = (n.clone(), m.clone(), k.clone());
        let c1 = conj(eq(n.clone(), z()), eq(k.clone(), z()));
        let c2 = fresh(move |n_| {
            all(vec![
                eq(n1.clone(), sc(n_)),
                eq(m1.clone(), z()),
                eq(k1.clone(), z()),
            ])
        });
        let c3 = fresh3(move |n_, m_, p| {
            all(vec![
                eq(n2.clone(), sc(n_.clone())),
                eq(m2.clone(), sc(m_)),
                addo(m2.clone(), p.clone(), k2.clone()),
                mulo(n_, m2.clone(), p),
            ])
        });
        disj(c1, disj(c2, c3))
    })
}
/// Relational evaluator for expressions over x: x | one | two | plus(a,b) | times(a,b); values are Peano numerals.
pub(crate) fn evalo(e: T, x: T, v: T) -> Goal {
    delay(move || {
        let (e1, x1, v1) = (e.clone(), x.clone(), v.clone());
        let (e2, x2, v2) = (e.clone(), x.clone(), v.clone());
        let leaf = disj(
            conj(eq(e.clone(), atom("x")), eq(v.clone(), x.clone())),
            disj(
                conj(eq(e.clone(), atom("one")), eq(v.clone(), peano(1))),
                conj(eq(e.clone(), atom("two")), eq(v.clone(), peano(2))),
            ),
        );
        let plus = fresh2(move |a, b| {
            let (x1, v1, e1) = (x1.clone(), v1.clone(), e1.clone());
            fresh2(move |va, vb| {
                all(vec![
                    eq(e1.clone(), app("plus", vec![a.clone(), b.clone()])),
                    evalo(a.clone(), x1.clone(), va.clone()),
                    evalo(b.clone(), x1.clone(), vb.clone()),
                    addo(va, vb, v1.clone()),
                ])
            })
        });
        let times = fresh2(move |a, b| {
            let (x2, v2, e2) = (x2.clone(), v2.clone(), e2.clone());
            fresh2(move |va, vb| {
                all(vec![
                    eq(e2.clone(), app("times", vec![a.clone(), b.clone()])),
                    evalo(a.clone(), x2.clone(), va.clone()),
                    evalo(b.clone(), x2.clone(), vb.clone()),
                    mulo(va, vb, v2.clone()),
                ])
            })
        });
        disj(leaf, disj(plus, times))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terms::{atom, list, show};

    #[test]
    fn appendo_runs_forwards() {
        let r = run(5, |q| {
            appendo(list(vec![atom("a")]), list(vec![atom("b")]), q)
        });
        assert_eq!(r.iter().map(show).collect::<Vec<_>>(), ["[a,b]"]);
    }

    #[test]
    fn addo_runs_backwards_as_subtraction() {
        let r = run(5, |q| addo(peano(2), q, peano(5)));
        assert_eq!(r.iter().map(from_peano).collect::<Vec<_>>(), [Some(3)]);
    }
}
