//! Stage 4, LAMBDA LIFTING (Johnsson): free variables become extra leading PARAMETERS of top-level supercombinators.
//! A `letrec` function that is only called becomes a `Direct` call with no allocation; used as a value it becomes a
//! partial application.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use crate::lang::{E, Name, app, if_, kids, let_, prim, size, var};
use crate::names::free_vars;

/// A supercombinator: all its former free variables are leading parameters.
pub(crate) struct Super {
    pub(crate) extra: usize,
    pub(crate) params: Vec<Name>,
    pub(crate) body: E,
}
/// Lifted code reuses `E`, with two conventions: `App(Var("@N"), args)` names supercombinator N (a global), and there is no Lam/LetRec.
pub(crate) struct Lifted {
    pub(crate) supers: Vec<Super>,
    pub(crate) main: E,
}
fn global(n: usize) -> E {
    E::Var(format!("@{n}").into())
}
fn global_index(e: &E) -> Option<usize> {
    match e {
        E::Var(x) => x.strip_prefix('@').and_then(|n| n.parse().ok()),
        _ => None,
    }
}
struct Lifter {
    supers: Vec<Super>,
    /// letrec name -> (supercombinator, its extra parameters)
    known: HashMap<Name, (usize, Vec<Name>)>,
    direct_calls: usize,
}
impl Lifter {
    /// A free occurrence of a known function needs that function's extras, not the function itself (Johnsson's closure of the sets).
    fn extras_for(&self, fv: BTreeSet<Name>) -> Vec<Name> {
        let mut out = BTreeSet::new();
        for x in fv {
            match self.known.get(&x) {
                Some((_, ex)) => out.extend(ex.iter().cloned()),
                None => {
                    out.insert(x);
                }
            }
        }
        out.into_iter().collect()
    }
    fn reference(&self, sc: usize, extras: &[Name]) -> E {
        // a partial application of a global to its extras: represented as `(@partial @N e1 e2 ...)`
        app(
            E::Var("@partial".into()),
            std::iter::once(global(sc))
                .chain(extras.iter().map(var))
                .collect(),
        )
    }
    fn define(&mut self, me: Option<&Name>, ps: &[Name], body: &E, extras: Vec<Name>) -> usize {
        let sc = self.supers.len();
        self.supers.push(Super {
            extra: extras.len(),
            params: [extras.clone(), ps.to_vec()].concat(),
            body: E::Int(0),
        });
        if let Some(f) = me {
            self.known.insert(f.clone(), (sc, extras));
        }
        let lifted = self.lift(body);
        self.supers[sc].body = lifted;
        sc
    }
    /// Requires unique binders: an extra argument is passed BY NAME at each call site, so no binder in between may shadow it.
    fn lift(&mut self, e: &E) -> E {
        match e {
            E::Int(k) => E::Int(*k),
            E::Var(x) => match self.known.get(x) {
                Some((sc, ex)) => self.reference(*sc, ex),
                None => var(x),
            },
            E::Prim(o, a, b) => prim(*o, self.lift(a), self.lift(b)),
            E::If(c, t, f) => if_(self.lift(c), self.lift(t), self.lift(f)),
            E::Let(x, d, b) => {
                let d2 = self.lift(d);
                let_(x.clone(), d2, self.lift(b))
            }
            E::Halt(a) => E::Halt(Box::new(self.lift(a))),
            E::Lam(ps, b) => {
                let extras = self.extras_for(free_vars(e));
                let sc = self.define(None, ps, b, extras.clone());
                self.reference(sc, &extras)
            }
            E::LetRec(f, ps, fb, rest) => {
                let mut fv = free_vars(&E::Lam(ps.clone(), fb.clone()));
                fv.remove(f);
                let extras = self.extras_for(fv);
                self.define(Some(f), ps, fb, extras);
                self.lift(rest) // no code at the definition site
            }
            E::App(f, a) => {
                let args: Vec<E> = a.iter().map(|x| self.lift(x)).collect();
                if let E::Var(g) = &**f
                    && let Some((sc, ex)) = self.known.get(g)
                    && self.supers[*sc].params.len() == ex.len() + args.len()
                {
                    self.direct_calls += 1;
                    return app(global(*sc), ex.iter().map(var).chain(args).collect());
                }
                app(self.lift(f), args)
            }
        }
    }
}
pub(crate) fn lift_program(e: &E) -> (Lifted, usize) {
    let mut l = Lifter {
        supers: vec![],
        known: HashMap::new(),
        direct_calls: 0,
    };
    let main = l.lift(e);
    (
        Lifted {
            supers: l.supers,
            main,
        },
        l.direct_calls,
    )
}
#[derive(Clone)]
enum PVal {
    Int(i64),
    Partial(usize, Rc<Vec<PVal>>),
}
fn p_int(v: PVal) -> i64 {
    match v {
        PVal::Int(k) => k,
        PVal::Partial(..) => panic!("integer expected"),
    }
}
impl Lifted {
    fn eval(&self, term: &E, locals: &mut Vec<(Name, PVal)>) -> PVal {
        let mark = locals.len();
        let r = match term {
            E::Int(k) => PVal::Int(*k),
            E::Var(x) => locals
                .iter()
                .rev()
                .find(|(n, _)| n == x)
                .unwrap_or_else(|| panic!("supercombinator has a free variable {x}"))
                .1
                .clone(),
            E::Prim(o, a, b) => {
                PVal::Int(o.apply(p_int(self.eval(a, locals)), p_int(self.eval(b, locals))))
            }
            E::If(c, t, f) => {
                let b = p_int(self.eval(c, locals)) != 0;
                self.eval(if b { t } else { f }, locals)
            }
            E::Let(x, d, b) => {
                let v = self.eval(d, locals);
                locals.push((x.clone(), v));
                self.eval(b, locals)
            }
            E::Halt(a) => self.eval(a, locals),
            E::App(f, a) => {
                if matches!(&**f, E::Var(x) if &**x == "@partial") {
                    let sc = global_index(&a[0]).expect("a global");
                    PVal::Partial(
                        sc,
                        Rc::new(a[1..].iter().map(|x| self.eval(x, locals)).collect()),
                    )
                } else {
                    let (sc, mut args) = match global_index(f) {
                        Some(sc) => (sc, vec![]),
                        None => match self.eval(f, locals) {
                            PVal::Partial(sc, held) => (sc, (*held).clone()),
                            PVal::Int(_) => panic!("calling a number"),
                        },
                    };
                    args.extend(a.iter().map(|x| self.eval(x, locals)));
                    let s = &self.supers[sc];
                    assert_eq!(s.params.len(), args.len(), "saturated call");
                    // a supercombinator sees ONLY its parameters
                    let mut frame: Vec<(Name, PVal)> = s.params.iter().cloned().zip(args).collect();
                    self.eval(&s.body, &mut frame)
                }
            }
            E::Lam(..) | E::LetRec(..) => panic!("lifting left a nested function"),
        };
        locals.truncate(mark);
        r
    }
    pub(crate) fn run(&self) -> i64 {
        p_int(self.eval(&self.main, &mut vec![]))
    }
    pub(crate) fn size(&self) -> usize {
        size(&self.main)
            + self
                .supers
                .iter()
                .map(|s| size(&s.body) + s.params.len())
                .sum::<usize>()
    }
    pub(crate) fn has_no_nested_functions(&self) -> bool {
        fn ok(e: &E) -> bool {
            !matches!(e, E::Lam(..) | E::LetRec(..)) && kids(e).iter().all(|k| ok(k))
        }
        ok(&self.main) && self.supers.iter().all(|s| ok(&s.body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{Fresh, unique};
    use crate::parser::parse;

    #[test]
    fn a_letrec_that_is_only_called_needs_no_closure() {
        let p = unique(
            &parse("(let a 3 (letrec sum (n) (if (< n 1) 0 (+ (* a n) (sum (- n 1)))) (sum 4)))"),
            &Fresh::default(),
        );
        let (lifted, direct) = lift_program(&p);
        assert!(lifted.has_no_nested_functions());
        assert!(direct > 0);
        assert_eq!(lifted.run(), 30);
        assert_eq!(lifted.supers[0].extra, 1, "`a` became an extra parameter");
    }

    #[test]
    fn a_function_used_as_a_value_becomes_a_partial_application() {
        let p = unique(
            &parse("(let a 2 (let f (fn (x) (* x a)) (let g f (g 21))))"),
            &Fresh::default(),
        );
        let (lifted, _) = lift_program(&p);
        assert!(lifted.has_no_nested_functions());
        assert_eq!(lifted.run(), 42);
    }
}
