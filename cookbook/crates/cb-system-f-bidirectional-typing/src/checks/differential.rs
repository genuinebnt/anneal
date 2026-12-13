//! Part C, the differential test: erase the annotations of a core term (keeping them only where a term is
//! synthesised) and the bidirectional checker must accept it at the core type.

use std::fmt::Write as _;

use crate::checks::generate::{Gen, Rng};
use crate::core::{core_ty, sub_core};
use crate::dk::{dk_check, dk_sub, dk_synth};
use crate::terms::{E, bx, eapp, prim_inc, show_e};
use crate::types::{Ty, show_ty};

/// Erase annotations the bidirectional checker does not need; keep them where a term is SYNTHESISED.
pub(crate) fn erase(env: &[(String, Ty)], e: &E) -> E {
    let ann = |x: &E| {
        let t = core_ty(env, x).expect("source term is well typed");
        match x {
            E::Var(_) => erase(env, x),
            _ => E::Ann(bx(erase(env, x)), t),
        }
    };
    match e {
        E::Lam(x, Some(a), b) if *e != prim_inc() => {
            let mut env2 = env.to_vec();
            env2.push((x.clone(), a.clone()));
            E::Lam(x.clone(), None, bx(erase(&env2, b)))
        }
        E::App(f, a) => eapp(ann(f), erase(env, a)),
        E::TLam(a, b) => E::TLam(a.clone(), bx(erase(env, b))),
        E::Ann(x, t) => E::Ann(bx(erase(env, x)), t.clone()),
        E::TApp(f, t) => E::TApp(bx(ann(f)), t.clone()),
        E::Rec(fs) => E::Ann(
            bx(E::Rec(
                fs.iter().map(|(l, x)| (l.clone(), erase(env, x))).collect(),
            )),
            core_ty(env, e).unwrap(),
        ),
        E::Proj(x, l) => E::Proj(bx(ann(x)), l.clone()),
        E::If(c, t, f) => E::If(bx(erase(env, c)), bx(erase(env, t)), bx(erase(env, f))),
        _ => e.clone(),
    }
}

pub fn differential(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut g = Gen::new(r);
    let (mut ok, mut annotated) = (0, 0);
    for i in 0..1500 {
        let (_, e) = g.typed_term(2 + i % 3, true, 4);
        let core = core_ty(&[], &e).unwrap();
        let surface = erase(&[], &e);
        if let Err(msg) = dk_check(&surface, &core) {
            panic!(
                "bidirectional checker rejected an erased well-typed term\n  core:    {}\n  surface: {}\n  type:    {}\n  error:   {msg}",
                show_e(&e),
                show_e(&surface),
                show_ty(&core)
            );
        }
        ok += 1;
        // fully annotated terms also synthesise, to something equivalent
        let syn = dk_synth(&e)
            .unwrap_or_else(|m| panic!("synthesis failed on annotated {}: {m}", show_e(&e)));
        assert!(
            sub_core(&syn, &core) && sub_core(&core, &syn) || dk_sub(&syn, &core),
            "{} vs {}",
            show_ty(&syn),
            show_ty(&core)
        );
        annotated += 1;
    }
    writeln!(out, "-- differential: {ok} erased terms accepted at their core type, {annotated} annotated terms synthesise an equivalent type").unwrap();
    out
}
