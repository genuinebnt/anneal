//! The semantics checks: progress and preservation on generated terms, and free theorems: every inhabitant of
//! `forall a. a -> a` is the identity, and so on.

use std::fmt::Write as _;

use crate::checks::generate::{Gen, Rng};
use crate::core::{core_ty, eval, is_val, step, sub_core};
use crate::parser::{pe, pty};
use crate::terms::{E, bx, eapp, prim_inc, show_e};
use crate::types::{Ty, show_ty, ty_eq};

pub fn preservation(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut g = Gen::new(r);
    let (mut terms, mut steps, mut shrunk) = (0, 0, 0);
    for i in 0..3000 {
        let (t, e) = g.typed_term(2 + i % 3, true, 4);
        let mut ty = core_ty(&[], &e).unwrap_or_else(|er| {
            panic!("generator produced an ill-typed term {}: {er}", show_e(&e))
        });
        assert!(
            sub_core(&ty, &t),
            "{} should have type <: {}",
            show_e(&e),
            show_ty(&t)
        );
        let mut cur = e.clone();
        let mut n = 0;
        while !is_val(&cur) {
            let next = step(&cur)
                .unwrap_or_else(|| panic!("PROGRESS violated: stuck at {}", show_e(&cur)));
            let t2 = core_ty(&[], &next).unwrap_or_else(|er| {
                panic!(
                    "PRESERVATION violated: {} -> {}: {er}",
                    show_e(&cur),
                    show_e(&next)
                )
            });
            assert!(
                sub_core(&t2, &ty),
                "type must not grow: {} -> {}",
                show_ty(&ty),
                show_ty(&t2)
            );
            shrunk += usize::from(!ty_eq(&t2, &ty));
            ty = t2;
            cur = next;
            n += 1;
            assert!(n < 5000, "no normal form");
        }
        steps += n;
        terms += 1;
    }
    writeln!(out, "-- progress + preservation: {terms} generated terms, {steps} reduction steps, type got strictly smaller (subsumption) {shrunk} times").unwrap();
    assert!(steps > 3000);
    out
}

/// Apply an expression of type `forall a. a -> a` etc. and evaluate to a value (the closed program is well-typed, so it terminates).
fn run_app(f: &E, targs: &[Ty], args: &[E]) -> E {
    let mut e = f.clone();
    for t in targs {
        e = E::TApp(bx(e), t.clone());
    }
    for a in args {
        e = eapp(e, a.clone());
    }
    eval(&e, 100_000).unwrap_or_else(|m| panic!("{m}"))
}
pub fn free_theorems(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut g = Gen::new(r);
    let samples = [
        E::Int(5),
        E::Bool(true),
        pe("{l = 3}"),
        pe(r"\x:Int. inc x"),
    ];
    let sample_tys = [Ty::Int, Ty::Bool, pty("{l: Int}"), pty("Int -> Int")];
    let (mut ids, mut consts, mut pick, mut church) = (0, 0, 0, 0);
    for _ in 0..300 {
        // forall a. a -> a : every inhabitant is the identity
        let e = g.closed(&pty("forall a. a -> a"), 4);
        for (t, v) in sample_tys.iter().zip(&samples) {
            assert_eq!(
                &run_app(&e, std::slice::from_ref(t), std::slice::from_ref(v)),
                v,
                "{} is not the identity",
                show_e(&e)
            );
        }
        ids += 1;
        // forall a b. a -> b -> a : const
        let e = g.closed(&pty("forall a. forall b. a -> b -> a"), 4);
        let out = run_app(&e, &[Ty::Int, Ty::Bool], &[E::Int(1), E::Bool(false)]);
        assert_eq!(out, E::Int(1), "{} is not const", show_e(&e));
        consts += 1;
        // forall a. a -> a -> a : returns one of its arguments, and for Int it is one of the two given numbers
        let e = g.closed(&pty("forall a. a -> a -> a"), 4);
        let out = run_app(&e, &[Ty::Int], &[E::Int(10), E::Int(20)]);
        assert!(
            out == E::Int(10) || out == E::Int(20),
            "{} invented a value: {}",
            show_e(&e),
            show_e(&out)
        );
        pick += 1;
        // forall a. (a -> a) -> a -> a : naturality. f^n x computed with inc (from 0) and with a function that does inc twice
        let e = g.closed(&pty("forall a. (a -> a) -> a -> a"), 5);
        let once = run_app(&e, &[Ty::Int], &[prim_inc(), E::Int(0)]);
        let twice = run_app(&e, &[Ty::Int], &[pe(r"\y:Int. inc (inc y)"), E::Int(0)]);
        let (E::Int(a), E::Int(b)) = (&once, &twice) else {
            panic!("not numbers")
        };
        assert_eq!(*b, 2 * *a, "{} breaks parametricity", show_e(&e));
        let at_bool = run_app(&e, &[Ty::Bool], &[pe(r"\b:Bool. b"), E::Bool(true)]);
        assert_eq!(at_bool, E::Bool(true));
        church += 1;
    }
    writeln!(out, "-- free theorems: {ids} identities, {consts} consts, {pick} pickers, {church} Church numerals behave parametrically").unwrap();
    out
}
