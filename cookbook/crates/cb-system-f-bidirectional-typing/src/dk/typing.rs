//! The two typing modes. CHECK `e <= A`: the type flows in, so a lambda reads its parameter type off `A -> B`.
//! SYNTHESISE `e => A`: the type flows out of variables, applications and annotations. `app_synth` types an
//! argument against a function type, instantiating any `forall` on the way.

use std::collections::BTreeMap;

use crate::dk::{Dk, Item};
use crate::terms::{E, subst_ty_e};
use crate::types::{R, Ty, forall, fresh_name, fun, show_norm, subst_ty};

impl Dk {
    pub(super) fn check(&mut self, e: &E, a: &Ty) -> R<()> {
        let a = self.apply(a);
        if let Ty::Forall(y, body) = &a {
            let u = fresh_name(y);
            let pos = self.enter();
            self.ctx.push(Item::Uni(u.clone()));
            let e2 = match e {
                E::TLam(x, b) => subst_ty_e(b, x, &Ty::Var(u.clone())), // explicit `/\x.` names the rigid variable
                _ => e.clone(),
            };
            self.check(&e2, &subst_ty(body, y, &Ty::Var(u)))?;
            self.leave(pos);
            return Ok(());
        }
        match (e, &a) {
            (E::Lam(x, None, b), Ty::Fun(p, r)) => {
                let pos = self.enter();
                self.ctx.push(Item::Var(x.clone(), (**p).clone()));
                self.check(b, r)?;
                self.leave(pos);
                Ok(())
            }
            (E::Lam(x, None, b), Ty::Ex(n)) => {
                let (n1, n2) = self.split(*n)?;
                let pos = self.enter();
                self.ctx.push(Item::Var(x.clone(), Ty::Ex(n1)));
                self.check(b, &Ty::Ex(n2))?;
                self.leave(pos);
                Ok(())
            }
            (E::If(c, t, f), _) => {
                self.check(c, &Ty::Bool)?;
                self.check(t, &a)?;
                self.check(f, &a)
            }
            (E::Rec(fs), Ty::Rec(ft))
                if fs.len() == ft.len() && fs.iter().all(|(l, _)| ft.contains_key(l)) =>
            {
                for (l, x) in fs {
                    self.check(x, &ft[l])?;
                }
                Ok(())
            }
            _ => {
                let t = self.synth(e)?;
                let t = self.apply(&t);
                self.sub(&t, &a)
            }
        }
    }
    pub(super) fn synth(&mut self, e: &E) -> R<Ty> {
        match e {
            E::Int(_) => Ok(Ty::Int),
            E::Bool(_) => Ok(Ty::Bool),
            E::Var(x) => self
                .ctx
                .iter()
                .rev()
                .find_map(|i| match i {
                    Item::Var(n, t) if n == x => Some(self.apply(t)),
                    _ => None,
                })
                .ok_or(format!("unbound variable `{x}`")),
            E::Ann(x, t) => {
                self.wf(t)?;
                self.check(x, t)?;
                Ok(t.clone())
            }
            E::Lam(x, None, b) => {
                let (n1, n2) = (self.fresh(), self.fresh());
                self.ctx.push(Item::Ex(n1));
                self.ctx.push(Item::Ex(n2));
                let pos = self.enter();
                self.ctx.push(Item::Var(x.clone(), Ty::Ex(n1)));
                self.check(b, &Ty::Ex(n2))?;
                self.leave(pos);
                Ok(fun(Ty::Ex(n1), Ty::Ex(n2)))
            }
            E::Lam(x, Some(a), b) => {
                self.wf(a)?;
                let pos = self.enter();
                self.ctx.push(Item::Var(x.clone(), a.clone()));
                let tb = self.synth(b)?;
                let tb = self.apply(&tb);
                self.escape_check(self.marker_pos(pos), &tb)?;
                self.leave(pos);
                Ok(fun(a.clone(), tb))
            }
            E::App(f, x) => {
                let tf = self.synth(f)?;
                let tf = self.apply(&tf);
                self.app_synth(&tf, x)
            }
            E::TLam(a, b) => {
                let u = fresh_name(a);
                let pos = self.enter();
                self.ctx.push(Item::Uni(u.clone()));
                let tb = self.synth(&subst_ty_e(b, a, &Ty::Var(u.clone())))?;
                let tb = self.apply(&tb);
                self.escape_check(self.marker_pos(pos), &tb)?;
                self.leave(pos);
                Ok(forall(a, subst_ty(&tb, &u, &Ty::Var(a.clone()))))
            }
            E::TApp(f, t) => {
                self.wf(t)?;
                let tf = self.synth(f)?;
                match self.apply(&tf) {
                    Ty::Forall(x, b) => Ok(subst_ty(&b, &x, t)),
                    other => Err(format!(
                        "cannot apply a type argument to {}",
                        show_norm(&other)
                    )),
                }
            }
            E::Rec(fs) => {
                let mut m = BTreeMap::new();
                for (l, x) in fs {
                    let t = self.synth(x)?;
                    m.insert(l.clone(), self.apply(&t));
                }
                Ok(Ty::Rec(m))
            }
            E::Proj(x, l) => {
                let t = self.synth(x)?;
                match self.apply(&t) {
                    Ty::Rec(m) => m
                        .get(l)
                        .cloned()
                        .ok_or(format!("no field `{l}` in {}", show_norm(&Ty::Rec(m)))),
                    Ty::Ex(_) => Err(format!(
                        "cannot project `.{l}` from a value of unknown type; annotate the parameter"
                    )),
                    other => Err(format!("cannot project `.{l}` from {}", show_norm(&other))),
                }
            }
            E::If(c, t, f) => {
                self.check(c, &Ty::Bool)?;
                let tt = self.synth(t)?;
                let tt = self.apply(&tt);
                self.check(f, &tt)?;
                Ok(tt)
            }
            E::Inc(x) => {
                self.check(x, &Ty::Int)?;
                Ok(Ty::Int)
            }
        }
    }
    /// `A . e =>> C`: what is the result of applying something of type `A` to `e`?
    fn app_synth(&mut self, a: &Ty, e: &E) -> R<Ty> {
        match self.apply(a) {
            Ty::Forall(x, b) => {
                let n = self.fresh();
                self.ctx.push(Item::Ex(n));
                self.app_synth(&subst_ty(&b, &x, &Ty::Ex(n)), e)
            }
            Ty::Ex(n) => {
                let (n1, n2) = self.split(n)?;
                self.check(e, &Ty::Ex(n1))?;
                Ok(Ty::Ex(n2))
            }
            Ty::Fun(p, r) => {
                self.check(e, &p)?;
                Ok(*r)
            }
            other => Err(format!(
                "not a function: this has type {}",
                show_norm(&other)
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::dk::dk_synth;
    use crate::parser::pe;
    use crate::types::show_norm;

    #[test]
    fn a_higher_rank_parameter_needs_its_annotation() {
        let annotated = r"((\f. if f true then f 1 else 2) : (forall a. a -> a) -> Int) (\x. x)";
        assert_eq!(show_norm(&dk_synth(&pe(annotated)).unwrap()), "Int");
        assert!(dk_synth(&pe(r"(\f. if f true then f 1 else 2) (\x. x)")).is_err());
    }

    #[test]
    fn explicit_type_application_instantiates_a_forall() {
        assert_eq!(
            show_norm(&dk_synth(&pe(r"(/\a. \x:a. x)[Int] 3")).unwrap()),
            "Int"
        );
        let err = dk_synth(&pe("3 [Int]")).unwrap_err();
        assert!(err.contains("cannot apply a type argument"), "{err}");
    }
}
