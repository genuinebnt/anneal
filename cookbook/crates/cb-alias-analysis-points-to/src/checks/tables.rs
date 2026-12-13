//! The three tables: soundness and precision over 1,500 random programs, the cost of each solver on large programs,
//! and how many store/load pairs an optimiser could reorder with each answer.

use std::fmt::Write as _;
use std::time::Instant;

use crate::andersen::run_andersen;
use crate::checks::generate::{Rng, gen_prog};
use crate::checks::soundness::{analyse, check_program};
use crate::constraints::gen_cons;
use crate::ir::Op;
use crate::steensgaard::run_steens;

pub fn precision_table() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- soundness + precision over 1500 random programs (8 vars, 26 stmts, calls and ifs)"
    )
    .unwrap();
    let mut tot = [0usize; 6];
    let mut strict_st = 0;
    for seed in 0..1500u64 {
        let mut r = Rng::new(0x9E37_79B9 ^ ((seed + 1) * 0x2545_F491));
        let p = gen_prog(&mut r, 8, 26, 12);
        check_program(&p, seed);
        let su = analyse(&p);
        let lens = [
            su.st_nf.len(),
            su.st_fs.len(),
            su.a_nf0.pairs.len(),
            su.a_fs0.pairs.len(),
            su.a_fs1.pairs.len(),
            su.fl.pairs.len(),
        ];
        for (t, l) in tot.iter_mut().zip(lens) {
            *t += l;
        }
        if su.st_fs.len() > su.a_fs0.pairs.len() {
            strict_st += 1;
        }
    }
    let names = [
        "Steensgaard field-insens",
        "Steensgaard field-sens",
        "Andersen k0 field-insens",
        "Andersen k0 field-sens",
        "Andersen k1 field-sens",
        "flow-sensitive (end)",
    ];
    for (n, t) in names.iter().zip(tot) {
        writeln!(out, "   {n:<26} may-alias pairs (sum over programs): {t}").unwrap();
    }
    writeln!(
        out,
        "   Steensgaard strictly coarser than Andersen on {strict_st}/1500 programs"
    )
    .unwrap();
    assert!(
        tot[0] >= tot[2]
            && tot[1] >= tot[3]
            && tot[3] >= tot[4]
            && tot[4] >= tot[5]
            && tot[2] >= tot[3]
    );
    assert!(
        strict_st > 0 && tot[3] > tot[4] && tot[4] > tot[5],
        "each refinement should win somewhere"
    );
    out
}

pub fn timing_table() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- scaling (large generated programs, k=0, field-sensitive; times are machine dependent)"
    )
    .unwrap();
    writeln!(
        out,
        "   {:>6} {:>6} | {:>9} {:>10} {:>8} | {:>9} {:>10} | {:>9} {:>7} | {:>8} {:>8}",
        "stmts",
        "vars",
        "and(ms)",
        "moved",
        "merged",
        "naive(ms)",
        "moved",
        "steens(ms)",
        "classes",
        "and prs",
        "st prs"
    )
    .unwrap();
    for &(n, nv) in &[(150usize, 20usize), (400, 60), (900, 130)] {
        let mut r = Rng::new(1234 + n as u64);
        let p = gen_prog(&mut r, nv, n, 4);
        let c = gen_cons(&p, 0, true);
        let nm = nv.min(150);
        let t = Instant::now();
        let a = run_andersen(&c, nm, true, true);
        let t_a = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let nv_ = run_andersen(&c, nm, false, false);
        let t_n = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let (sp, classes) = run_steens(&c, nm);
        let t_s = t.elapsed().as_secs_f64() * 1e3;
        assert_eq!(
            a.pairs, nv_.pairs,
            "optimisations must not change the solution"
        );
        assert!(a.pairs.is_subset(&sp));
        writeln!(
            out,
            "   {:>6} {:>6} | {:>9.2} {:>10} {:>8} | {:>9.2} {:>10} | {:>9.2} {:>7} | {:>8} {:>8}",
            n,
            nv,
            t_a,
            a.st.moved,
            a.st.merged,
            t_n,
            nv_.st.moved,
            t_s,
            classes,
            a.pairs.len(),
            sp.len()
        )
        .unwrap();
    }
    out
}

/// How many (store, load) pairs on the same field could an optimiser reorder? That needs "the two bases do not alias".
pub fn reorder_table() -> String {
    let mut out = String::new();
    writeln!(out,
        "-- optimiser view: store/load pairs on the same field that may be reordered (bases provably distinct)"
    ).unwrap();
    let (mut total, mut ste, mut and, mut rust) = (0usize, 0usize, 0usize, 0usize);
    for seed in 0..300u64 {
        let mut r = Rng::new(77 + seed * 31);
        let p = gen_prog(&mut r, 8, 26, 0); // straight-line, no calls
        let su = analyse(&p);
        let mut ops = vec![]; // (base, field, is_store)
        for s in &p.body {
            match s.op {
                Op::Load { y, f, .. } => ops.push((y, f, false)),
                Op::Store { x, f, .. } => ops.push((x, f, true)),
                _ => {}
            }
        }
        for i in 0..ops.len() {
            for j in i + 1..ops.len() {
                let (a, b) = (ops[i], ops[j]);
                if a.1 != b.1 || !(a.2 || b.2) {
                    continue;
                }
                total += 1;
                let key = (a.0.min(b.0), a.0.max(b.0));
                let distinct = a.0 != b.0;
                if distinct && !su.st_fs.contains(&key) {
                    ste += 1;
                }
                if distinct && !su.a_fs0.pairs.contains(&key) {
                    and += 1;
                }
                if distinct {
                    rust += 1; // IF both bases were live `&mut` bindings, the borrow checker would rule out overlap
                }
            }
        }
    }
    writeln!(out,
        "   dependent-looking pairs: {total};  Steensgaard frees {ste}, Andersen frees {and}, all-`&mut` bases would free {rust}"
    ).unwrap();
    writeln!(out,
        "   (the last figure is a hypothetical UPPER bound: every distinct base would have to be a live `&mut`. These programs copy pointers"
    ).unwrap();
    writeln!(out,
        "   freely, so they do not satisfy that, and two `&T` may alias. The analyses must be sound for the program as written.)"
    ).unwrap();
    assert!(ste <= and && and <= rust);
    out
}
