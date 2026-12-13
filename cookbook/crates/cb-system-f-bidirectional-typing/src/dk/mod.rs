//! Part B, the bidirectional checker of Dunfield and Krishnaswami, with an ORDERED context. This module holds the
//! context and its operations: markers, existentials and their solutions, well-formedness, and the scope rule that a
//! solution `^a := t` may only mention what is declared before `^a`. Subtyping and the two typing modes live in the
//! two child modules.

mod subtype; // a <: b, and instantiating an existential
mod typing; // check and synthesise

use std::collections::BTreeSet;

use crate::terms::E;
use crate::types::{R, Ty, ex_ids, fun, fv_ty, mono, show_norm, show_ty};

#[derive(Clone, Debug)]
enum Item {
    Uni(String),
    Ex(usize),
    Solved(usize, Ty),
    Marker(usize),
    Var(String, Ty),
}
pub(crate) struct Dk {
    ctx: Vec<Item>,
    next: usize,
}
impl Dk {
    pub(crate) fn new() -> Self {
        Dk {
            ctx: vec![],
            next: 0,
        }
    }
    /// Open a scope. Positions in the context shift whenever an existential is split in place, so scopes are closed by
    /// FINDING their marker again, never by remembering a length.
    fn enter(&mut self) -> usize {
        let id = self.fresh();
        self.ctx.push(Item::Marker(id));
        id
    }
    fn marker_pos(&self, id: usize) -> usize {
        self.ctx
            .iter()
            .position(|i| matches!(i, Item::Marker(m) if *m == id))
            .expect("scope marker present")
    }
    fn leave(&mut self, id: usize) {
        let p = self.marker_pos(id);
        self.ctx.truncate(p);
    }
    fn fresh(&mut self) -> usize {
        self.next += 1;
        self.next
    }
    fn ex_pos(&self, n: usize) -> Option<usize> {
        self.ctx
            .iter()
            .position(|i| matches!(i, Item::Ex(m) | Item::Solved(m, _) if *m == n))
    }
    /// `[Gamma]A`: replace solved existentials by their solutions.
    fn apply(&self, t: &Ty) -> Ty {
        match t {
            Ty::Ex(n) => match self.ctx.iter().find_map(|i| match i {
                Item::Solved(m, s) if m == n => Some(s),
                _ => None,
            }) {
                Some(s) => self.apply(s),
                None => t.clone(),
            },
            Ty::Fun(a, b) => fun(self.apply(a), self.apply(b)),
            Ty::Forall(x, b) => Ty::Forall(x.clone(), Box::new(self.apply(b))),
            Ty::Rec(m) => Ty::Rec(m.iter().map(|(l, t)| (l.clone(), self.apply(t))).collect()),
            _ => t.clone(),
        }
    }
    fn wf(&self, t: &Ty) -> R<()> {
        let mut fs = BTreeSet::new();
        fv_ty(t, &mut fs);
        for x in fs {
            if !self
                .ctx
                .iter()
                .any(|i| matches!(i, Item::Uni(u) if *u == x))
            {
                return Err(format!("unbound type variable `{x}`"));
            }
        }
        Ok(())
    }
    /// Every existential and rigid variable of `t` must be declared before `^n`: this is what stops scope escape.
    fn wf_before(&self, n: usize, t: &Ty) -> bool {
        let Some(idx) = self.ex_pos(n) else {
            return false;
        };
        let mut ids = vec![];
        ex_ids(t, &mut ids);
        let mut fs = BTreeSet::new();
        fv_ty(t, &mut fs);
        ids.iter().all(|m| self.ex_pos(*m).is_some_and(|p| p < idx))
            && fs.iter().all(|x| {
                self.ctx
                    .iter()
                    .position(|i| matches!(i, Item::Uni(u) if u == x))
                    .is_some_and(|p| p < idx)
            })
    }
    fn solve(&mut self, n: usize, t: &Ty) -> R<()> {
        let idx = self.ex_pos(n).ok_or("unknown existential")?;
        if !matches!(self.ctx[idx], Item::Ex(_)) {
            return Err("existential already solved".into());
        }
        if !mono(t) {
            return Err(format!(
                "cannot instantiate ^{n} with the polymorphic type {} (inference is predicative)",
                show_ty(t)
            ));
        }
        if !self.wf_before(n, t) {
            return Err(format!(
                "cannot solve ^{n} := {}: it mentions a variable that is out of scope at ^{n} (escape)",
                show_norm(t)
            ));
        }
        self.ctx[idx] = Item::Solved(n, t.clone());
        Ok(())
    }
    /// Replace `^n` by `^n2, ^n1, ^n = ^n1 -> ^n2` in place (the new variables come right before it).
    fn split(&mut self, n: usize) -> R<(usize, usize)> {
        let idx = self.ex_pos(n).ok_or("unknown existential")?;
        if !matches!(self.ctx[idx], Item::Ex(_)) {
            return Err("existential already solved".into());
        }
        let (n1, n2) = (self.fresh(), self.fresh());
        self.ctx.splice(
            idx..=idx,
            [
                Item::Ex(n2),
                Item::Ex(n1),
                Item::Solved(n, fun(Ty::Ex(n1), Ty::Ex(n2))),
            ],
        );
        Ok((n1, n2))
    }
    fn occurs(&self, n: usize, t: &Ty) -> bool {
        let mut ids = vec![];
        ex_ids(&self.apply(t), &mut ids);
        ids.contains(&n)
    }
    fn escape_check(&self, pos: usize, t: &Ty) -> R<()> {
        let mut ids = vec![];
        ex_ids(&self.apply(t), &mut ids);
        if ids
            .iter()
            .any(|m| self.ex_pos(*m).is_some_and(|p| p >= pos))
        {
            return Err("the result type mentions an unknown created inside its scope; add a type annotation".into());
        }
        Ok(())
    }
}
pub(crate) fn dk_synth(e: &E) -> R<Ty> {
    let mut d = Dk::new();
    let t = d.synth(e)?;
    Ok(d.apply(&t))
}
pub(crate) fn dk_check(e: &E, t: &Ty) -> R<()> {
    let mut d = Dk::new();
    d.wf(t)?;
    d.check(e, t)
}
pub(crate) fn dk_sub(a: &Ty, b: &Ty) -> bool {
    Dk::new().sub(a, b).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{pe, pty};

    #[test]
    fn an_unannotated_lambda_synthesises_an_existential() {
        assert_eq!(show_norm(&dk_synth(&pe(r"\x. x")).unwrap()), "^a -> ^a");
    }

    #[test]
    fn self_application_fails_the_occurs_check() {
        let err = dk_synth(&pe(r"\x. x x")).unwrap_err();
        assert!(err.contains("occurs check"), "{err}");
    }

    #[test]
    fn checking_mode_reads_parameter_types_off_the_expected_type() {
        assert!(
            dk_check(
                &pe(r"\f. \x. f (f x)"),
                &pty("forall a. (a -> a) -> a -> a")
            )
            .is_ok()
        );
        assert!(dk_check(&pe(r"\x. x"), &pty("Int -> Bool")).is_err());
    }
}
