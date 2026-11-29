//! Subtyping checks: hand-written width, depth and variance facts, random reflexivity and chains on both checkers,
//! and Liskov substitutability: a value of a subtype, used only through the supertype, never gets stuck.

use std::fmt::Write as _;

use crate::checks::generate::{Gen, Rng};
use crate::core::{core_ty, eval, sub_core};
use crate::dk::dk_sub;
use crate::parser::{pe, pty};
use crate::terms::{E, bx, eapp};
use crate::types::{Ty, fun, rec_ty, show_ty};

pub fn subtyping(r: &mut Rng) -> String {
    let mut out = String::new();
    // hand-written facts: width, depth, variance
    let yes = [
        ("{a: Int, b: Bool}", "{a: Int}"),
        ("{a: {x: Int, y: Int}}", "{a: {x: Int}}"),
        ("Int", "Top"),
        ("Top -> Int", "Int -> Int"),
        ("Int -> {a: Int, b: Int}", "Int -> {a: Int}"),
        ("{a: Int} -> Int", "{a: Int, b: Int} -> Top"),
        ("forall a. a -> a", "forall b. b -> b"),
        (
            "({a: Int, b: Int} -> Int) -> Int",
            "({a: Int} -> Int) -> Int",
        ),
    ];
    let no = [
        ("{a: Int}", "{a: Int, b: Bool}"),
        ("Int -> Int", "Top -> Int"),
        ("Int -> Int", "Int -> Bool"),
        ("{a: Int}", "{a: Bool}"),
        ("Top", "Int"),
        (
            "({a: Int} -> Int) -> Int",
            "({a: Int, b: Int} -> Int) -> Int",
        ),
        ("forall a. a -> a", "forall a. a -> Int"),
    ];
    for (a, b) in yes {
        assert!(
            sub_core(&pty(a), &pty(b)) && dk_sub(&pty(a), &pty(b)),
            "{a} <: {b}"
        );
    }
    for (a, b) in no {
        assert!(
            !sub_core(&pty(a), &pty(b)) && !dk_sub(&pty(a), &pty(b)),
            "{a} must NOT be <: {b}"
        );
    }
    // the bidirectional checker is strictly more powerful on quantifiers: it can instantiate on the left
    assert!(
        dk_sub(&pty("forall a. a -> a"), &pty("Int -> Int"))
            && !sub_core(&pty("forall a. a -> a"), &pty("Int -> Int"))
    );
    assert!(
        dk_sub(&pty("Int -> Int"), &pty("Int -> Int"))
            && !dk_sub(&pty("Int -> Int"), &pty("forall a. a -> a"))
    );
    // random properties
    let mut g = Gen::new(r);
    let (mut refl, mut trans, mut chains) = (0, 0, 0);
    for _ in 0..3000 {
        let a = g.closed_ty(3, false);
        assert!(
            sub_core(&a, &a) && dk_sub(&a, &a),
            "reflexivity: {}",
            show_ty(&a)
        );
        refl += 1;
        let up = g.super_of(&a);
        let down = g.sub_of(&a);
        assert!(
            sub_core(&a, &up) && dk_sub(&a, &up),
            "{} <: {}",
            show_ty(&a),
            show_ty(&up)
        );
        assert!(
            sub_core(&down, &a) && dk_sub(&down, &a),
            "{} <: {}",
            show_ty(&down),
            show_ty(&a)
        );
        // transitivity along a chain down <: a <: up, and the two checkers agree on random unrelated pairs
        assert!(sub_core(&down, &up));
        chains += 1;
        let other = g.closed_ty(2, false);
        let (x, y) = (sub_core(&a, &other), dk_sub(&a, &other));
        assert_eq!(
            x,
            y,
            "core and bidirectional subtyping disagree on {} <: {}",
            show_ty(&a),
            show_ty(&other)
        );
        if sub_core(&other, &a) && x {
            trans += 1;
            assert!(sub_core(&other, &other)); // antisymmetry up to equivalence would be checked here
        }
    }
    writeln!(out, "-- subtyping: {refl} reflexive, {chains} generated chains sub <: t <: super, both checkers agree; mutual-subtype pairs: {trans}").unwrap();
    out
}

fn liskov_use(g: &mut Gen, v: &E, ty: &Ty, depth: usize) -> usize {
    if depth == 0 {
        return 0;
    }
    let mut uses = 0;
    match ty {
        Ty::Rec(m) => {
            for (l, ft) in m {
                let p = E::Proj(bx(v.clone()), l.clone());
                let out = eval(&p, 10_000).unwrap_or_else(|e| {
                    panic!(
                        "projection `{l}` from a value used at {} got stuck: {e}",
                        show_ty(ty)
                    )
                });
                let got = core_ty(&[], &out).unwrap();
                assert!(
                    sub_core(&got, ft),
                    "field `{l}` promised {} but is {}",
                    show_ty(ft),
                    show_ty(&got)
                );
                uses += 1 + liskov_use(g, &out, ft, depth - 1);
            }
        }
        Ty::Fun(a, b) => {
            let arg = g.closed(a, 3);
            let out = eval(&eapp(v.clone(), arg), 100_000)
                .unwrap_or_else(|e| panic!("call through {} got stuck: {e}", show_ty(ty)));
            let got = core_ty(&[], &out).unwrap();
            assert!(
                sub_core(&got, b),
                "result promised {} but is {}",
                show_ty(b),
                show_ty(&got)
            );
            uses += 1 + liskov_use(g, &out, b, depth - 1);
        }
        _ => {}
    }
    uses
}
pub fn liskov(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut g = Gen::new(r);
    let (mut cases, mut uses) = (0, 0);
    for i in 0..1500 {
        let sup = g.closed_ty(2 + i % 2, false);
        let sub = g.sub_of(&sup);
        assert!(sub_core(&sub, &sup));
        let v = eval(&g.closed(&sub, 3), 100_000).unwrap();
        // substitutability: the value of the SUBtype is used strictly through the SUPERtype
        uses += liskov_use(&mut g, &v, &sup, 3);
        cases += 1;
    }
    writeln!(out, "-- Liskov substitutability: {cases} (subtype value, supertype use) pairs, {uses} field reads/calls, none stuck, all results at the promised type").unwrap();
    // and why contravariance matters: a function that needs a field cannot stand in for one that is offered less
    let f = pe(r"\r:{a:Int, b:Int}. r.b");
    let bad = fun(rec_ty(vec![("a", Ty::Int)]), Ty::Int);
    assert!(!sub_core(&core_ty(&[], &f).unwrap(), &bad));
    let stuck = eval(&eapp(f, pe("{a = 1}")), 100);
    assert!(
        core_ty(&[], &eapp(pe(r"\r:{a:Int, b:Int}. r.b"), pe("{a = 1}"))).is_err()
            && stuck.is_err(),
        "the unsound call is rejected statically and gets stuck dynamically"
    );
    out
}
