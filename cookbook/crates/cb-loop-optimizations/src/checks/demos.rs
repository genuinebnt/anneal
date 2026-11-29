//! Three directed demos: LICM on a top-tested `for` versus a `do-while`, a conditional check that must not be
//! hoisted, and the whole pipeline on one loop with its dump.

use std::fmt::Write as _;

use crate::bounds::hoist_checks;
use crate::checks::generate::{Rng, random_inputs};
use crate::front::{E, S, lower};
use crate::interp::{interp, same};
use crate::ir::{ALEN, BOp, Ins, NARR};
use crate::licm::licm;
use crate::nests::Mem2;
use crate::strength::{dce, strength_reduce};
use crate::unroll::unroll;

/// LICM on the same invariant load in a top-tested `for` and in a `do-while`: only the second may hoist it.
pub fn demo_licm_shapes() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- LICM safety: an invariant load in a top-tested for versus a do-while"
    )
    .unwrap();
    let load = |arr| E::Ld(arr, Box::new(E::C(3)), false);
    let acc = S::Assign(2, E::Bin(BOp::Add, Box::new(E::V(2)), Box::new(load(1))));
    let for_loop = lower(&[S::For {
        iv: 8,
        lo: 0,
        hi: E::V(0),
        step: 1,
        body: vec![acc.clone()],
    }]);
    let do_loop = lower(&[S::DoWhile {
        iv: 8,
        n: E::V(0),
        body: vec![acc],
    }]);
    for (name, f) in [("for", for_loop), ("do-while", do_loop)] {
        let mut g = f.clone();
        let n = licm(&mut g);
        let loads_in_loop = g
            .blocks
            .iter()
            .enumerate()
            .filter(|(i, _)| *i > 0)
            .flat_map(|(_, b)| &b.ins)
            .filter(|i| matches!(i, Ins::Load(..)))
            .count();
        writeln!(
            out,
            "   {name:<9} hoisted {n} instructions, loads left in blocks 1..: {loads_in_loop}"
        )
        .unwrap();
        let (mut rng, mut ok) = (Rng::new(5), 0);
        for _ in 0..50 {
            let (regs, mem) = random_inputs(&mut rng);
            assert!(same(&interp(&f, &regs, &mem).0, &interp(&g, &regs, &mem).0));
            ok += 1;
        }
        writeln!(out, "   {ok} inputs agree before/after").unwrap();
        if name == "for" {
            assert!(
                loads_in_loop >= 1,
                "the body of a top-tested loop may run zero times: the (non-speculable) load must stay"
            );
        } else {
            writeln!(out, "{}", g.dump()).unwrap();
            assert_eq!(
                loads_in_loop, 0,
                "do-while body always runs: its load dominates the exit and can be hoisted"
            );
        }
    }
    out
}

/// Directed counterexample (random programs rarely build this shape): a check that does not run on every iteration must stay.
/// A check that runs only on some iterations must stay in the loop: hoisting it would trap a valid run.
pub fn demo_conditional_check() -> String {
    let mut out = String::new();
    let guard = E::Bin(BOp::Lt, Box::new(E::V(8)), Box::new(E::C(3)));
    let body = vec![S::If(
        guard,
        vec![S::Store(0, E::V(8), false, E::C(7))],
        vec![],
    )];
    let f0 = lower(&[S::For {
        iv: 8,
        lo: 0,
        hi: E::V(0),
        step: 1,
        body,
    }]);
    let mut f = f0.clone();
    assert_eq!(hoist_checks(&mut f), 0, "a conditional check was hoisted");
    let mut regs = vec![0; 8];
    regs[0] = ALEN + 4; // the loop counts past the array, but only i < 3 is ever used as an index
    let mem: Mem2 = vec![vec![0; ALEN as usize]; NARR];
    let (a, b) = (interp(&f0, &regs, &mem).0, interp(&f, &regs, &mem).0);
    assert!(a.is_ok() && same(&a, &b));
    writeln!(out, "-- bounds hoist: `for i in 0..20 {{ if i < 3 {{ a[i] = 7 }} }}` keeps its check (hoisting it would trap a valid run)").unwrap();
    out
}

/// Strength reduction, bounds hoisting, unrolling, LICM and DCE on `a[i] = i*4 + a[i+1]`, with the savings and the
/// final IR.
pub fn demo_strength() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- strength reduction + unroll + bounds hoist on `for i in 0..n {{ a[i] = i*4 + a[i+1] }}`"
    )
    .unwrap();
    let body = vec![S::Store(
        0,
        E::V(8),
        false,
        E::Bin(
            BOp::Add,
            Box::new(E::Bin(BOp::Mul, Box::new(E::V(8)), Box::new(E::C(4)))),
            Box::new(E::Ld(
                0,
                Box::new(E::Bin(BOp::Add, Box::new(E::V(8)), Box::new(E::C(1)))),
                false,
            )),
        ),
    )];
    let f0 = lower(&[S::For {
        iv: 8,
        lo: 0,
        hi: E::V(0),
        step: 1,
        body,
    }]);
    let mut f = f0.clone();
    let counts = (
        strength_reduce(&mut f),
        hoist_checks(&mut f),
        unroll(&mut f),
        licm(&mut f),
        dce(&mut f),
    );
    writeln!(
        out,
        "   rewrites (sr, checks, unroll, licm, dce removed) = {counts:?}"
    )
    .unwrap();
    let mut rng = Rng::new(9);
    let (mut c0, mut c1, mut w0, mut w1) = (0, 0, 0, 0);
    for n in 0..=11 {
        let mut regs = vec![0; 8];
        regs[0] = n;
        let mem: Mem2 = (0..NARR)
            .map(|a| {
                (0..ALEN)
                    .map(|i| i * (a as i64 + 1) + rng.range(0, 3))
                    .collect()
            })
            .collect();
        let (a, ia, ca) = interp(&f0, &regs, &mem);
        let (b, ib, cb) = interp(&f, &regs, &mem);
        assert!(same(&a, &b), "n={n}: {a:?} vs {b:?}");
        c0 += ia;
        c1 += ib;
        w0 += ca;
        w1 += cb;
    }
    writeln!(
        out,
        "   dynamic instructions over n=0..11: {c0} -> {c1}; weighted cost {w0} -> {w1}"
    )
    .unwrap();
    assert!(w1 < w0);
    writeln!(out, "{}", f.dump()).unwrap();
    out
}
