//! Algorithmic subtyping `a <: b`, and instantiation of an existential to the left or the right of a type. `forall`
//! on the left is instantiated with a fresh existential; on the right it becomes a fresh rigid variable.

use crate::dk::{Dk, Item};
use crate::types::{R, Ty, fresh_name, mono, show_norm, subst_ty};

impl Dk {
    /// Subtyping `a <: b`, updating the context with existential solutions.
    pub(crate) fn sub(&mut self, a: &Ty, b: &Ty) -> R<()> {
        let (a, b) = (self.apply(a), self.apply(b));
        match (&a, &b) {
            (_, Ty::Top) | (Ty::Int, Ty::Int) | (Ty::Bool, Ty::Bool) => Ok(()),
            (Ty::Var(x), Ty::Var(y)) if x == y => Ok(()),
            (Ty::Ex(x), Ty::Ex(y)) if x == y => Ok(()),
            (_, Ty::Forall(y, body)) => {
                let u = fresh_name(y);
                let pos = self.enter();
                self.ctx.push(Item::Uni(u.clone()));
                self.sub(&a, &subst_ty(body, y, &Ty::Var(u)))?;
                self.leave(pos);
                Ok(())
            }
            (Ty::Forall(x, body), _) => {
                let e = self.fresh();
                let pos = self.enter();
                self.ctx.push(Item::Ex(e));
                self.sub(&subst_ty(body, x, &Ty::Ex(e)), &b)?;
                self.leave(pos);
                Ok(())
            }
            (Ty::Fun(a1, a2), Ty::Fun(b1, b2)) => {
                self.sub(b1, a1)?;
                self.sub(a2, b2)
            }
            (Ty::Rec(fa), Ty::Rec(fb)) => {
                for (l, tb) in fb {
                    match fa.get(l) {
                        None => {
                            return Err(format!(
                                "missing field `{l}`: {} is not a subtype of {}",
                                show_norm(&a),
                                show_norm(&b)
                            ));
                        }
                        Some(ta) => self.sub(ta, tb)?,
                    }
                }
                Ok(())
            }
            (Ty::Ex(x), _) => {
                if self.occurs(*x, &b) {
                    return Err(format!("occurs check: ^{x} occurs in {}", show_norm(&b)));
                }
                self.inst(*x, &b, true)
            }
            (_, Ty::Ex(y)) => {
                if self.occurs(*y, &a) {
                    return Err(format!("occurs check: ^{y} occurs in {}", show_norm(&a)));
                }
                self.inst(*y, &a, false)
            }
            _ => Err(format!(
                "type mismatch: {} is not a subtype of {}",
                show_norm(&a),
                show_norm(&b)
            )),
        }
    }
    /// `^n :=< t` (left = true, meaning ^n <: t) or `t :=< ^n` (left = false, meaning t <: ^n).
    fn inst(&mut self, n: usize, t: &Ty, left: bool) -> R<()> {
        let t = self.apply(t);
        if let Ty::Ex(m) = &t {
            if *m == n {
                return Ok(());
            }
            // reach: solve whichever of the two is declared later in terms of the earlier one
            let (pn, pm) = (
                self.ex_pos(n).ok_or("unknown")?,
                self.ex_pos(*m).ok_or("unknown")?,
            );
            return if pm > pn {
                self.solve(*m, &Ty::Ex(n))
            } else {
                self.solve(n, &t)
            };
        }
        if mono(&t) && self.wf_before(n, &t) {
            return self.solve(n, &t);
        }
        match &t {
            Ty::Fun(a1, a2) => {
                let (n1, n2) = self.split(n)?;
                // the argument flips polarity, the result keeps it
                self.inst(n1, a1, !left)?;
                let a2 = self.apply(a2);
                self.inst(n2, &a2, left)
            }
            Ty::Forall(b, body) if left => {
                let u = fresh_name(b);
                let pos = self.enter();
                self.ctx.push(Item::Uni(u.clone()));
                self.inst(n, &subst_ty(body, b, &Ty::Var(u)), true)?;
                self.leave(pos);
                Ok(())
            }
            Ty::Forall(b, body) => {
                let e = self.fresh();
                let pos = self.enter();
                self.ctx.push(Item::Ex(e));
                self.inst(n, &subst_ty(body, b, &Ty::Ex(e)), false)?;
                self.leave(pos);
                Ok(())
            }
            Ty::Rec(_) => Err(format!(
                "cannot instantiate ^{n} with a record containing polymorphic fields: {}",
                show_norm(&t)
            )),
            _ => Err(format!(
                "cannot instantiate ^{n} with {}: a variable would escape its scope",
                show_norm(&t)
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::dk::dk_sub;
    use crate::parser::pty;

    #[test]
    fn a_polymorphic_type_is_a_subtype_of_each_instance_not_the_reverse() {
        assert!(dk_sub(&pty("forall a. a -> a"), &pty("Int -> Int")));
        assert!(!dk_sub(&pty("Int -> Int"), &pty("forall a. a -> a")));
    }

    #[test]
    fn a_rigid_variable_cannot_escape_into_an_instance() {
        assert!(!dk_sub(&pty("forall a. a -> a"), &pty("Int -> Bool")));
        assert!(dk_sub(&pty("forall a. a -> a"), &pty("forall b. b -> b")));
    }
}
