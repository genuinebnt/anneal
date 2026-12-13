//! Names. Free variables of a term, and stage 0, UNIQUIFY: give every binder a different name, so later passes can
//! move code under other binders without capturing a variable.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use crate::lang::{E, Name, app, if_, kids, lam, let_, prim};

pub(crate) fn free_vars(e: &E) -> BTreeSet<Name> {
    let mut out = BTreeSet::new();
    match e {
        E::Var(x) => {
            out.insert(x.clone());
        }
        E::Lam(ps, b) => {
            out = free_vars(b);
            ps.iter().for_each(|p| {
                out.remove(p);
            });
        }
        E::Let(x, d, b) => {
            out = free_vars(b);
            out.remove(x);
            out.extend(free_vars(d));
        }
        E::LetRec(f, ps, fb, rest) => {
            out = free_vars(fb);
            ps.iter().for_each(|p| {
                out.remove(p);
            });
            out.extend(free_vars(rest));
            out.remove(f);
        }
        other => kids(other).iter().for_each(|k| out.extend(free_vars(k))),
    }
    out
}
#[derive(Default)]
pub(crate) struct Fresh(Cell<usize>);
impl Fresh {
    /// '.' and '%' never occur in source names, so generated names cannot collide with them.
    pub(crate) fn name(&self, base: &str) -> Name {
        self.0.set(self.0.get() + 1);
        format!("{base}.{}", self.0.get()).into()
    }
}
/// Rename every binder to a new name; free variables keep theirs.
fn uniquify(e: &E, env: &mut Vec<(Name, Name)>, fresh: &Fresh) -> E {
    let base = |n: &Name| n.split('.').next().unwrap_or("v").to_string();
    let go = |e: &E, env: &mut Vec<(Name, Name)>| uniquify(e, env, fresh);
    let bind = |ns: &[Name], env: &mut Vec<(Name, Name)>| -> Vec<Name> {
        ns.iter()
            .map(|n| {
                let new = fresh.name(&base(n));
                env.push((n.clone(), new.clone()));
                new
            })
            .collect()
    };
    match e {
        E::Int(k) => E::Int(*k),
        E::Var(x) => E::Var(
            env.iter()
                .rev()
                .find(|(old, _)| old == x)
                .map_or_else(|| x.clone(), |p| p.1.clone()),
        ),
        E::Prim(o, a, b) => prim(*o, go(a, env), go(b, env)),
        E::If(c, t, f) => if_(go(c, env), go(t, env), go(f, env)),
        E::App(f, a) => app(go(f, env), a.iter().map(|x| go(x, env)).collect()),
        E::Halt(a) => E::Halt(Box::new(go(a, env))),
        E::Lam(ps, b) => {
            let mark = env.len();
            let ps2 = bind(ps, env);
            let b2 = go(b, env);
            env.truncate(mark);
            lam(ps2, b2)
        }
        E::Let(x, d, b) => {
            let d2 = go(d, env);
            let mark = env.len();
            let x2 = bind(std::slice::from_ref(x), env).remove(0);
            let b2 = go(b, env);
            env.truncate(mark);
            let_(x2, d2, b2)
        }
        E::LetRec(f, ps, fb, rest) => {
            let mark = env.len();
            let f2 = bind(std::slice::from_ref(f), env).remove(0);
            let inner = env.len();
            let ps2 = bind(ps, env);
            let fb2 = go(fb, env);
            env.truncate(inner);
            let rest2 = go(rest, env);
            env.truncate(mark);
            E::LetRec(f2, ps2, Rc::new(fb2), Box::new(rest2))
        }
    }
}
pub(crate) fn unique(e: &E, fresh: &Fresh) -> E {
    uniquify(e, &mut vec![], fresh)
}
pub(crate) fn all_names(e: &E, used: &mut BTreeSet<Name>, bound: &mut Vec<Name>) {
    match e {
        E::Var(x) => {
            used.insert(x.clone());
        }
        E::Lam(ps, _) => bound.extend(ps.iter().cloned()),
        E::Let(x, ..) => bound.push(x.clone()),
        E::LetRec(f, ps, ..) => {
            bound.push(f.clone());
            bound.extend(ps.iter().cloned());
        }
        _ => {}
    }
    kids(e).iter().for_each(|k| all_names(k, used, bound));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn names(v: &[&str]) -> BTreeSet<Name> {
        v.iter().map(|s| Name::from(*s)).collect()
    }

    #[test]
    fn a_lambda_binds_its_parameters_and_letrec_binds_itself() {
        assert_eq!(free_vars(&parse("(fn (x) (+ x y))")), names(&["y"]));
        assert_eq!(
            free_vars(&parse("(letrec f (n) (f n) (f z))")),
            names(&["z"])
        );
    }

    #[test]
    fn uniquify_gives_every_binder_its_own_name() {
        let u = unique(&parse("(let y 1 (+ y (let y 10 y)))"), &Fresh::default());
        let (mut used, mut bound) = (BTreeSet::new(), vec![]);
        all_names(&u, &mut used, &mut bound);
        assert_eq!(bound.len(), 2);
        assert_ne!(bound[0], bound[1]);
    }
}
