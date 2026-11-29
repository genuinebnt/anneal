//! The differential checks: NbE against the naive normaliser on random terms, and conversion against beta-eta
//! normal forms (symmetric, transitive, and eta really tested).

use std::fmt::Write as _;

use crate::checks::generate::{Rng, Sty, gen_tm, gen_tm_from, nat_fn};
use crate::checks::naive::{eta_short, nf_naive, strip};
use crate::core::{Tm, show_tm};
use crate::nbe::{Val, eval, nbe_nf, var};
use crate::unify::unify;

pub fn test_nbe_vs_naive(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut sizes = 0;
    for i in 0..1000 {
        let ctx = [Sty::N, nat_fn()];
        let ty = if i % 4 == 0 { nat_fn() } else { Sty::N };
        let t = gen_tm(r, &ty, &ctx, 3 + i % 3, i % 2 == 0);
        let want = strip(&nf_naive(&t));
        let got = strip(&nbe_nf(ctx.len(), &t));
        assert_eq!(
            got,
            want,
            "NbE and substitution disagree on {}",
            show_tm(&mut vec!["n".into(), "f".into()], &t, 0)
        );
        sizes += 1;
    }
    writeln!(out,
        "-- NbE vs naive substitution normaliser: {sizes} random System T terms (open, with neutrals) give identical normal forms"
    ).unwrap();
    out
}

pub fn test_conversion(r: &mut Rng) -> String {
    let mut out = String::new();
    let ctx = [Sty::N, nat_fn()];
    let env: Vec<Val> = (0..ctx.len()).map(var).collect();
    let (mut eq_pairs, mut eta_only, mut chains) = (0, 0, 0);
    for i in 0..600 {
        let ty = if i % 3 == 0 { nat_fn() } else { Sty::N };
        let base = gen_tm(r, &ty, &ctx, 3, false);
        // a chain a ~ b ~ c of convertible rewrites, plus an independent term d
        let a = gen_tm_from(r, &base, &ty);
        let b = gen_tm_from(r, &a, &ty);
        let c = gen_tm_from(r, &b, &ty);
        let d = gen_tm(r, &ty, &ctx, 3, false);
        let conv = |x: &Tm, y: &Tm| unify(ctx.len(), &eval(&env, x), &eval(&env, y)).is_ok();
        for (x, y) in [(&a, &b), (&b, &c), (&a, &c), (&base, &c)] {
            assert!(
                conv(x, y) && conv(y, x),
                "convertible rewrites must be convertible (symmetric)"
            );
        }
        chains += 1;
        // transitivity and symmetry against the independent term, with the beta-eta normal form as ground truth
        let beta_eta = |x: &Tm| strip(&eta_short(&nf_naive(x)));
        let truth = |x: &Tm, y: &Tm| beta_eta(x) == beta_eta(y);
        for x in [&a, &b, &c] {
            assert_eq!(
                beta_eta(x),
                beta_eta(&base),
                "the oracle agrees that every rewrite preserves the beta-eta normal form"
            );
            eta_only += usize::from(strip(&nf_naive(x)) != strip(&nf_naive(&base)));
        }
        assert_eq!(conv(&a, &d), truth(&a, &d));
        assert_eq!(conv(&d, &a), conv(&a, &d), "symmetry");
        if conv(&a, &d) {
            eq_pairs += 1;
            assert!(conv(&c, &d), "transitivity: a ~ c and a ~ d imply c ~ d");
        }
    }
    assert!(
        eta_only > 0,
        "the sample must contain pairs that only the eta rule identifies, or eta is not being tested"
    );
    writeln!(out,
        "-- conversion: {chains} chains a~b~c checked symmetric/transitive; {eta_only} rewrites differ from their base up to eta only;"
    ).unwrap();
    writeln!(out,
        "   {eq_pairs} coincidentally equal independent pairs; conversion agrees with beta-eta normal forms on every independent pair"
    ).unwrap();
    out
}
