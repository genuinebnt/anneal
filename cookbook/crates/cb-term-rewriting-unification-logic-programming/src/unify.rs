//! Section 1: UNIFICATION three ways, all with the occurs check.
//!
//! - Robinson: recursive, over a substitution map.
//! - Martelli-Montanari: a set of equations transformed by the delete, decompose, conflict, swap, eliminate and
//!   occurs-check rules.
//! - Union-find on a term graph, near-linear: merge the two classes BEFORE recursing into the children, so shared
//!   subterms are visited once. A cycle is found by one acyclicity check at the end.

use std::collections::HashMap;

use crate::terms::T::{F, V};
use crate::terms::{T, vars_of};

pub(crate) type Sub = HashMap<usize, T>;
pub(crate) fn walk(t: &T, s: &Sub) -> T {
    let mut t = t.clone();
    while let V(v) = &t {
        match s.get(v) {
            Some(n) => t = n.clone(),
            None => break,
        }
    }
    t
}
pub(crate) fn occurs(v: usize, t: &T, s: &Sub) -> bool {
    match walk(t, s) {
        V(w) => w == v,
        F(_, a) => a.iter().any(|x| occurs(v, x, s)),
    }
}
/// Resolve through a (possibly triangular) substitution all the way down.
pub(crate) fn apply_full(t: &T, s: &Sub) -> T {
    match walk(t, s) {
        V(v) => V(v),
        F(f, a) => F(f, a.iter().map(|x| apply_full(x, s)).collect()),
    }
}
/// One-pass simultaneous substitution (used when the codomain may mention the domain variables).
pub(crate) fn subst1(t: &T, s: &Sub) -> T {
    match t {
        V(v) => s.get(v).cloned().unwrap_or(V(*v)),
        F(f, a) => F(f.clone(), a.iter().map(|x| subst1(x, s)).collect()),
    }
}
pub(crate) fn unify_r(a: &T, b: &T, s: &mut Sub) -> bool {
    let (a, b) = (walk(a, s), walk(b, s));
    match (a, b) {
        (V(x), V(y)) if x == y => true,
        (V(x), t) | (t, V(x)) => {
            if occurs(x, &t, s) {
                false
            } else {
                s.insert(x, t);
                true
            }
        }
        (F(f, xs), F(g, ys)) => {
            f == g && xs.len() == ys.len() && xs.iter().zip(&ys).all(|(p, q)| unify_r(p, q, s))
        }
    }
}
/// Robinson, made idempotent at the end.
pub(crate) fn mgu_robinson(a: &T, b: &T) -> Option<Sub> {
    let mut s = Sub::new();
    if !unify_r(a, b, &mut s) {
        return None;
    }
    Some(s.keys().map(|k| (*k, apply_full(&V(*k), &s))).collect())
}
/// Martelli-Montanari: transform the equation set until it is in solved form.
pub(crate) fn mgu_mm(a: &T, b: &T) -> Option<Sub> {
    let mut eqs = vec![(a.clone(), b.clone())];
    let mut sol: Vec<(usize, T)> = vec![];
    while let Some((l, r)) = eqs.pop() {
        if l == r {
            continue; // delete
        }
        match (l, r) {
            (F(f, xs), F(g, ys)) => {
                if f != g || xs.len() != ys.len() {
                    return None; // conflict
                }
                eqs.extend(xs.into_iter().zip(ys)); // decompose
            }
            (t @ F(..), V(x)) => eqs.push((V(x), t)), // swap
            (V(x), t) => {
                let mut vs = vec![];
                vars_of(&t, &mut vs);
                if vs.contains(&x) {
                    return None; // occurs check
                }
                let one: Sub = [(x, t.clone())].into();
                for e in eqs.iter_mut() {
                    *e = (subst1(&e.0, &one), subst1(&e.1, &one)); // eliminate
                }
                for s in sol.iter_mut() {
                    s.1 = subst1(&s.1, &one);
                }
                sol.push((x, t));
            }
        }
    }
    Some(sol.into_iter().collect())
}

/// Near-linear unification on a term DAG with union-find.
pub(crate) enum Kind {
    Var(usize),
    Fun(String, Vec<usize>),
}
pub(crate) struct Dag {
    pub(crate) parent: Vec<usize>,
    pub(crate) kind: Vec<Kind>,
}
impl Dag {
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]]; // path halving
            x = self.parent[x];
        }
        x
    }
    pub(crate) fn build(&mut self, t: &T, vars: &mut HashMap<usize, usize>) -> usize {
        match t {
            V(v) => {
                if let Some(n) = vars.get(v) {
                    return *n;
                }
                let n = self.kind.len();
                self.kind.push(Kind::Var(*v));
                self.parent.push(n);
                vars.insert(*v, n);
                n
            }
            F(f, a) => {
                let kids: Vec<usize> = a.iter().map(|x| self.build(x, vars)).collect();
                let n = self.kind.len();
                self.kind.push(Kind::Fun(f.clone(), kids));
                self.parent.push(n);
                n
            }
        }
    }
    pub(crate) fn unify(&mut self, a: usize, b: usize) -> bool {
        let mut work = vec![(a, b)];
        while let Some((a, b)) = work.pop() {
            let (ra, rb) = (self.find(a), self.find(b));
            if ra == rb {
                continue;
            }
            match (&self.kind[ra], &self.kind[rb]) {
                (Kind::Var(_), _) => self.parent[ra] = rb,
                (_, Kind::Var(_)) => self.parent[rb] = ra,
                (Kind::Fun(f, xs), Kind::Fun(g, ys)) => {
                    if f != g || xs.len() != ys.len() {
                        return false;
                    }
                    let pairs: Vec<(usize, usize)> =
                        xs.iter().copied().zip(ys.iter().copied()).collect();
                    self.parent[ra] = rb; // merge FIRST: revisiting this pair is now a no-op, which is what makes it near-linear
                    work.extend(pairs);
                }
            }
        }
        true
    }
    pub(crate) fn acyclic(&mut self) -> bool {
        let n = self.kind.len();
        let mut state = vec![0u8; n]; // 0 new, 1 on stack, 2 done
        fn dfs(d: &mut Dag, x: usize, st: &mut Vec<u8>) -> bool {
            let r = d.find(x);
            match st[r] {
                1 => return false,
                2 => return true,
                _ => {}
            }
            st[r] = 1;
            let kids = if let Kind::Fun(_, k) = &d.kind[r] {
                k.clone()
            } else {
                vec![]
            };
            for k in kids {
                if !dfs(d, k, st) {
                    return false;
                }
            }
            st[r] = 2;
            true
        }
        (0..n).all(|x| dfs(self, x, &mut state))
    }
    fn extract(&mut self, x: usize, memo: &mut HashMap<usize, T>) -> T {
        let r = self.find(x);
        if let Some(t) = memo.get(&r) {
            return t.clone();
        }
        let t = match &self.kind[r] {
            Kind::Var(v) => V(*v),
            Kind::Fun(f, k) => {
                let (f, k) = (f.clone(), k.clone());
                F(f, k.into_iter().map(|c| self.extract(c, memo)).collect())
            }
        };
        memo.insert(r, t.clone());
        t
    }
}
pub(crate) fn mgu_uf(a: &T, b: &T) -> Option<Sub> {
    let mut d = Dag {
        parent: vec![],
        kind: vec![],
    };
    let mut vars = HashMap::new();
    let (na, nb) = (d.build(a, &mut vars), d.build(b, &mut vars));
    if !d.unify(na, nb) || !d.acyclic() {
        return None;
    }
    let mut memo = HashMap::new();
    let mut s = Sub::new();
    for (v, n) in vars {
        let t = d.extract(n, &mut memo);
        if t != V(v) {
            s.insert(v, t);
        }
    }
    Some(s)
}
pub(crate) fn canon(t: &T) -> T {
    let mut vs = vec![];
    vars_of(t, &mut vs);
    let m: Sub = vs.iter().enumerate().map(|(i, v)| (*v, V(i))).collect();
    subst1(t, &m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terms::app;

    #[test]
    fn the_occurs_check_rejects_x_equals_f_of_x_in_all_three() {
        let (x, fx) = (V(0), app("f", vec![V(0)]));
        assert!(mgu_robinson(&x, &fx).is_none());
        assert!(mgu_mm(&x, &fx).is_none());
        assert!(mgu_uf(&x, &fx).is_none());
    }

    #[test]
    fn each_unifier_makes_both_sides_equal() {
        // f(X, g(Y)) =? f(g(Z), X): X := g(Z), then g(Y) = g(Z)
        let a = app("f", vec![V(0), app("g", vec![V(1)])]);
        let b = app("f", vec![app("g", vec![V(2)]), V(0)]);
        for s in [mgu_robinson(&a, &b), mgu_mm(&a, &b), mgu_uf(&a, &b)] {
            let s = s.expect("unifiable");
            assert_eq!(apply_full(&a, &s), apply_full(&b, &s));
        }
    }
}
