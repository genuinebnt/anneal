//! The seeded generator and TYPE-DIRECTED generation: build a term for a requested type, never guess and filter.
//! Also random types, and a random supertype or subtype of a given type.

use std::collections::BTreeMap;

use crate::core::sub_core;
use crate::terms::{E, bx, eapp, elam, evar, prim_inc};
use crate::types::{Ty, forall, fun, rec_ty, show_ty, tvar};

/// A seeded xorshift generator.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub(crate) struct Gen<'a> {
    r: &'a mut Rng,
    n: usize,
}
const LABELS: [&str; 4] = ["l", "m", "p", "q"];
impl<'a> Gen<'a> {
    pub(crate) fn new(r: &'a mut Rng) -> Gen<'a> {
        Gen { r, n: 0 }
    }
    fn name(&mut self, p: &str) -> String {
        self.n += 1;
        format!("{p}{}", self.n)
    }
    fn gen_ty(&mut self, d: usize, tvs: &mut Vec<String>, poly: bool) -> Ty {
        let k = if d == 0 {
            self.r.below(4)
        } else {
            self.r.below(10)
        };
        match k {
            0 => Ty::Int,
            1 => Ty::Bool,
            2 => {
                if tvs.is_empty() {
                    Ty::Int
                } else {
                    tvar(&tvs[self.r.below(tvs.len())].clone())
                }
            }
            3 => {
                if self.r.below(3) == 0 {
                    Ty::Top
                } else {
                    Ty::Int
                }
            }
            4..=6 => fun(self.gen_ty(d - 1, tvs, poly), self.gen_ty(d - 1, tvs, poly)),
            7 | 8 => {
                let mut m = BTreeMap::new();
                for _ in 0..1 + self.r.below(3) {
                    let l = LABELS[self.r.below(4)];
                    let t = self.gen_ty(d - 1, tvs, poly);
                    m.insert(l.to_string(), t);
                }
                Ty::Rec(m)
            }
            _ if poly => {
                let a = self.name("a");
                tvs.push(a.clone());
                let b = self.gen_ty(d - 1, tvs, poly);
                tvs.pop();
                forall(&a, b)
            }
            _ => Ty::Int,
        }
    }
    pub(crate) fn closed_ty(&mut self, d: usize, poly: bool) -> Ty {
        self.gen_ty(d, &mut vec![], poly)
    }
    fn gen_term(&mut self, t: &Ty, env: &[(String, Ty)], d: usize) -> Option<E> {
        for _ in 0..4 {
            let k = self.r.below(9);
            if let Some(e) = self.option(k, t, env, d) {
                return Some(e);
            }
        }
        self.intro(t, env, d)
    }
    fn option(&mut self, k: usize, t: &Ty, env: &[(String, Ty)], d: usize) -> Option<E> {
        match k {
            0 => {
                let c: Vec<&(String, Ty)> = env.iter().filter(|(_, ty)| sub_core(ty, t)).collect();
                (!c.is_empty()).then(|| evar(&c[self.r.below(c.len())].0))
            }
            _ if d == 0 => None,
            1 => {
                // (\x:T. body) arg : an explicit redex whose argument has the exact parameter type
                let pt = self.closed_ty(1, false);
                let x = self.name("x");
                let mut env2 = env.to_vec();
                env2.push((x.clone(), pt.clone()));
                let body = self.gen_term(t, &env2, d - 1)?;
                Some(eapp(
                    elam(&x, Some(pt.clone()), body),
                    self.gen_term(&pt, env, d - 1)?,
                ))
            }
            2 => {
                // polymorphic identity instantiated at the target type
                let a = self.name("a");
                let id = E::TLam(a.clone(), bx(elam("i", Some(tvar(&a)), evar("i"))));
                Some(eapp(
                    E::TApp(bx(id), t.clone()),
                    self.gen_term(t, env, d - 1)?,
                ))
            }
            3 => {
                let (a, b) = (self.name("a"), self.name("b"));
                let k = E::TLam(
                    a.clone(),
                    bx(E::TLam(
                        b.clone(),
                        bx(elam(
                            "u",
                            Some(tvar(&a)),
                            elam("v", Some(tvar(&b)), evar("u")),
                        )),
                    )),
                );
                let other = self.closed_ty(1, false);
                let ke = E::TApp(bx(E::TApp(bx(k), t.clone())), other.clone());
                Some(eapp(
                    eapp(ke, self.gen_term(t, env, d - 1)?),
                    self.gen_term(&other, env, d - 1)?,
                ))
            }
            4 => {
                // branches are annotated with the target so they are comparable even if their exact types differ (extra fields)
                let ann = |e: E| E::Ann(bx(e), t.clone());
                Some(E::If(
                    bx(self.gen_term(&Ty::Bool, env, d - 1)?),
                    bx(ann(self.gen_term(t, env, d - 1)?)),
                    bx(ann(self.gen_term(t, env, d - 1)?)),
                ))
            }
            5 => {
                let l = LABELS[self.r.below(4)];
                let rt = rec_ty(vec![(l, t.clone()), ("z", Ty::Int)]);
                Some(E::Proj(bx(self.gen_term(&rt, env, d - 1)?), l.to_string()))
            }
            6 => {
                let c: Vec<&(String, Ty)> = env
                    .iter()
                    .filter(|(_, ty)| matches!(ty, Ty::Fun(_, r) if sub_core(r, t)))
                    .collect();
                if c.is_empty() {
                    return None;
                }
                let (f, ft) = c[self.r.below(c.len())].clone();
                let Ty::Fun(p, _) = ft else { return None };
                Some(eapp(evar(&f), self.gen_term(&p, env, d - 1)?))
            }
            7 if *t == Ty::Int => Some(eapp(prim_inc(), self.gen_term(&Ty::Int, env, d - 1)?)),
            _ => None,
        }
    }
    fn intro(&mut self, t: &Ty, env: &[(String, Ty)], d: usize) -> Option<E> {
        match t {
            Ty::Int | Ty::Top => Some(E::Int(self.r.below(10) as i64)),
            Ty::Bool => Some(E::Bool(self.r.below(2) == 0)),
            Ty::Fun(a, b) => {
                let x = self.name("x");
                let mut env2 = env.to_vec();
                env2.push((x.clone(), (**a).clone()));
                Some(elam(
                    &x,
                    Some((**a).clone()),
                    self.gen_term(b, &env2, d.saturating_sub(1))?,
                ))
            }
            Ty::Forall(a, b) => Some(E::TLam(
                a.clone(),
                bx(self.gen_term(b, env, d.saturating_sub(1))?),
            )),
            Ty::Rec(m) => {
                let mut fs = vec![];
                for (l, ft) in m {
                    fs.push((l.clone(), self.gen_term(ft, env, d.saturating_sub(1))?));
                }
                if !m.contains_key("z") && self.r.below(3) == 0 {
                    fs.push(("z".into(), E::Int(7))); // width: an extra field the type does not mention
                }
                Some(E::Rec(fs))
            }
            Ty::Var(_) | Ty::Ex(_) => None,
        }
    }
    /// A random type together with an inhabitant. Some random types are EMPTY (`forall a. a` has no closed term, which is
    /// parametricity again), so keep drawing until the generator finds a term.
    pub(crate) fn typed_term(&mut self, ty_depth: usize, poly: bool, d: usize) -> (Ty, E) {
        loop {
            let t = self.closed_ty(ty_depth, poly);
            for _ in 0..8 {
                if let Some(e) = self.gen_term(&t, &[], d) {
                    return (t, e);
                }
            }
        }
    }
    pub(crate) fn closed(&mut self, t: &Ty, d: usize) -> E {
        for _ in 0..50 {
            if let Some(e) = self.gen_term(t, &[], d) {
                return e;
            }
        }
        panic!("generator failed for {}", show_ty(t));
    }
    pub(crate) fn super_of(&mut self, t: &Ty) -> Ty {
        match t {
            Ty::Int | Ty::Bool => {
                if self.r.below(3) == 0 {
                    Ty::Top
                } else {
                    t.clone()
                }
            }
            Ty::Fun(a, b) => {
                if self.r.below(6) == 0 {
                    Ty::Top
                } else {
                    fun(self.sub_of(a), self.super_of(b))
                }
            }
            Ty::Rec(m) => {
                if self.r.below(8) == 0 {
                    return Ty::Top;
                }
                let mut out = BTreeMap::new();
                for (l, ft) in m {
                    if self.r.below(4) != 0 {
                        out.insert(l.clone(), self.super_of(ft));
                    }
                }
                Ty::Rec(out)
            }
            _ => t.clone(),
        }
    }
    pub(crate) fn sub_of(&mut self, t: &Ty) -> Ty {
        match t {
            Ty::Top => self.closed_ty(2, false),
            Ty::Fun(a, b) => fun(self.super_of(a), self.sub_of(b)),
            Ty::Rec(m) => {
                let mut out: BTreeMap<String, Ty> = m
                    .iter()
                    .map(|(l, ft)| (l.clone(), self.sub_of(ft)))
                    .collect();
                for l in ["p", "q", "r"] {
                    if !out.contains_key(l) && self.r.below(3) == 0 {
                        out.insert(l.into(), self.closed_ty(1, false));
                    }
                }
                Ty::Rec(out)
            }
            _ => t.clone(),
        }
    }
}
