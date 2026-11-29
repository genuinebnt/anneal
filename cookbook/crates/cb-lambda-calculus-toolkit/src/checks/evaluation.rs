//! The strategy table, named vs de Bruijn evaluation, Church-Rosser, and the two machines against the reducer.

use std::fmt::Write;

use crate::debruijn::{db, from_db};
use crate::encodings::{lib, nf};
use crate::machine::whnf_machine;
use crate::named::{alpha_eq, show};
use crate::random::{Rng, random_closed};
use crate::reduce::{Out, Strat, run, run_db, run_random, step};

/// The strategy table: steps to a result under each strategy, and where each one gives up.
pub fn demo_strategies() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- strategy table: steps to reach a result (F = gave up)"
    )
    .unwrap();
    let cases = [
        ("(\\x y. y) omega", r"(\x y. y) omega"),
        ("(\\x. x x) (id id)", r"(\x. x x) (id id)"),
        ("add 2 2", r"add (succ (succ zero)) (succ (succ zero))"),
        ("omega", "omega"),
    ];
    writeln!(
        out,
        "{:<20} {:>8} {:>12} {:>8} {:>8}",
        "term", "normal", "applicative", "by-name", "by-value"
    )
    .unwrap();
    for (name, src) in cases {
        let t = lib(src);
        let cell = |s| match run(&t, s, 5_000, 5_000) {
            Out::Done(_, n) => n.to_string(),
            Out::Fuel(_) => "F".into(),
        };
        writeln!(
            out,
            "{name:<20} {:>8} {:>12} {:>8} {:>8}",
            cell(Strat::Normal),
            cell(Strat::Applicative),
            cell(Strat::ByName),
            cell(Strat::ByValue)
        )
        .unwrap();
    }
    // normal order finds the normal form that applicative order never reaches
    let t = lib(r"(\x y. y) omega");
    assert!(matches!(run(&t, Strat::Normal, 100, 1000), Out::Done(..)));
    assert!(matches!(
        run(&t, Strat::Applicative, 100, 1000),
        Out::Fuel(_)
    ));
    assert!(matches!(run(&t, Strat::ByValue, 100, 1000), Out::Fuel(_)));
    assert!(matches!(run(&t, Strat::ByName, 100, 1000), Out::Done(..)));
    // omega: every strategy runs out of fuel, one beta step at a time; it reduces to itself
    let w = lib("omega");
    for s in [
        Strat::Normal,
        Strat::Applicative,
        Strat::ByName,
        Strat::ByValue,
    ] {
        assert!(
            matches!(run(&w, s, 1000, 1000), Out::Fuel(_)),
            "omega must exhaust fuel under {s:?}"
        );
    }
    assert_eq!(
        step(&w, Strat::Normal).unwrap(),
        w,
        "omega reduces to itself"
    );
    out
}

/// The named and de Bruijn reducers take the same steps to the same normal form on 4000 runs.
pub fn named_vs_db(r: &mut Rng) -> String {
    let mut out = String::new();
    let (mut done, mut fuel) = (0, 0);
    for i in 0..2000 {
        let t = random_closed(r, 4 + i % 3);
        for applicative in [false, true] {
            let s = if applicative {
                Strat::Applicative
            } else {
                Strat::Normal
            };
            let a = run(&t, s, 300, 3000);
            let b = run_db(&db(&t), applicative, 300, 3000);
            match (&a, &b) {
                (Out::Done(x, n1), Out::Done(y, n2)) => {
                    assert_eq!(n1, n2, "step counts differ on {}", show(&t));
                    assert_eq!(&db(x), y, "normal forms differ on {}", show(&t));
                    done += 1;
                }
                (Out::Fuel(n1), Out::Fuel(n2)) => {
                    assert_eq!(n1, n2);
                    fuel += 1;
                }
                _ => panic!(
                    "named and de Bruijn evaluators disagree on {}: {a:?} vs {b:?}",
                    show(&t)
                ),
            }
        }
    }
    writeln!(
        out,
        "named vs de Bruijn: 4000 runs identical ({done} normal forms, {fuel} gave up)"
    )
    .unwrap();
    assert!(
        done > 800,
        "generator should produce plenty of terminating terms"
    );
    out
}

/// Normal, applicative and random-redex order agree on every normal form they reach.
pub fn church_rosser(r: &mut Rng) -> String {
    let mut out = String::new();
    let (mut compared, mut no_only, mut ao_done, mut rnd_done) = (0, 0, 0, 0);
    for i in 0..2000 {
        let t = random_closed(r, 4 + i % 3);
        let no = run(&t, Strat::Normal, 400, 4000);
        let ao = run(&t, Strat::Applicative, 400, 4000);
        let rn = run_random(&t, r, 400, 4000);
        if let (Out::Done(a, _), Out::Done(b, _)) = (&no, &ao) {
            assert!(
                alpha_eq(a, b),
                "Church-Rosser violated (normal vs applicative) on {}",
                show(&t)
            );
            compared += 1;
        }
        if let (Out::Done(a, _), Out::Done(b, _)) = (&no, &rn) {
            assert!(
                alpha_eq(a, b),
                "Church-Rosser violated (normal vs random order) on {}",
                show(&t)
            );
            compared += 1;
        }
        if matches!(no, Out::Done(..)) && !matches!(ao, Out::Done(..)) {
            no_only += 1;
        }
        // normalisation theorem, one direction we can state without a fuel caveat: nothing terminates that
        // normal order can never finish; so a Done from AO or random with NO out of fuel is only a fuel artefact.
        ao_done += usize::from(matches!(ao, Out::Done(..)));
        rnd_done += usize::from(matches!(rn, Out::Done(..)));
    }
    writeln!(out,
        "Church-Rosser: {compared} pairwise normal-form comparisons agree; NO finished where AO gave up on {no_only} terms (AO finished {ao_done}, random {rnd_done})"
    ).unwrap();
    assert!(compared > 1000);
    out
}

/// Sharing in the Krivine machine, and both machines against the reducer on random terms.
pub fn machines(r: &mut Rng) -> String {
    let mut out = String::new();
    // sharing: `x` is used twice; by-need evaluates the argument once
    let t = lib(r"(\x. and x x) (not (not (not true)))");
    let (_, name) = whnf_machine(&t, false, 10_000).unwrap();
    let (_, need) = whnf_machine(&t, true, 10_000).unwrap();
    writeln!(
        out,
        "-- sharing: by-name betas={} forces={}, by-need betas={} forces={}",
        name.betas, name.forces, need.betas, need.forces
    )
    .unwrap();
    assert!(need.betas < name.betas && need.forces <= name.forces);
    // readback of both is beta-equal to the original (same normal form)
    let want = db(&nf(&t).unwrap());
    for need in [false, true] {
        let (rb, _) = whnf_machine(&t, need, 10_000).unwrap();
        let rb_t = from_db(&rb, 0, &[]);
        assert_eq!(db(&nf(&rb_t).unwrap()), want);
    }
    // omega never gets a WHNF
    assert!(
        whnf_machine(&lib("omega"), true, 5000).is_none()
            && whnf_machine(&lib("omega"), false, 5000).is_none()
    );
    // random closed terms: machine WHNF readback normalises to the same normal form as the term
    let mut ok = 0;
    for i in 0..1500 {
        let t = random_closed(r, 4 + i % 3);
        let Some(want) = (match run(&t, Strat::Normal, 300, 3000) {
            Out::Done(x, _) => Some(db(&x)),
            _ => None,
        }) else {
            continue;
        };
        for need in [false, true] {
            let Some((rb, c)) = whnf_machine(&t, need, 2000) else {
                panic!("machine ran out of fuel on a normalising term")
            };
            let got = match run(&from_db(&rb, 0, &[]), Strat::Normal, 2000, 20_000) {
                Out::Done(x, _) => db(&x),
                _ => panic!("readback did not normalise: {}", show(&t)),
            };
            assert_eq!(got, want, "machine (need={need}) disagrees on {}", show(&t));
            let _ = c;
        }
        ok += 1;
    }
    writeln!(
        out,
        "Krivine by-name and by-need agree with the reducer on {ok} terminating random terms"
    )
    .unwrap();
    out
}
