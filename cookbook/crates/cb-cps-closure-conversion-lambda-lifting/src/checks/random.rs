//! The random checks: free variables against an oracle, and 1500 random programs through every stage. Each stage
//! must give the source's result and keep its own shape (ANF, tail form, closed code, no nested functions).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::anf::{anf, is_anf};
use crate::checks::generate::{Rng, random_program};
use crate::closure::close_program;
use crate::cps::{cps_program, is_cps, plotkin_program, redexes, run_cps, source_redexes};
use crate::defun::Defun;
use crate::eval::{Meter, count_calls, eval, eval_tr, int};
use crate::lang::{E, Name, kids, show, size};
use crate::lift::lift_program;
use crate::names::{Fresh, all_names, free_vars, unique};

/// Oracle for `free_vars` by a different route: once all binders are distinct (and distinct from free names), free = used minus bound.
fn free_vars_oracle(e: &E) -> BTreeSet<Name> {
    let u = unique(e, &Fresh::default());
    let (mut used, mut bound) = (BTreeSet::new(), vec![]);
    all_names(&u, &mut used, &mut bound);
    assert_eq!(
        bound.len(),
        bound.iter().collect::<BTreeSet<_>>().len(),
        "uniquify made all binders distinct"
    );
    used.into_iter().filter(|x| !bound.contains(x)).collect()
}

const STAGES: [&str; 8] = [
    "source",
    "A-normal form",
    "CPS (Plotkin)",
    "CPS (one-pass)",
    "closure conv. (direct)",
    "closure conv. (of CPS)",
    "lambda lifted",
    "defunctionalised CPS",
];

/// Run every stage on one closed program; returns the common result and the code size after each stage.
pub(crate) fn all_stages(src: &E, direct_calls: &mut usize) -> (i64, [usize; 8]) {
    let want = int(&eval(src, &None, &mut Meter::default()));
    let fresh = Fresh::default();
    let u = unique(src, &fresh);
    assert_eq!(
        int(&eval(&u, &None, &mut Meter::default())),
        want,
        "uniquify: {}",
        show(src)
    );
    assert_eq!(
        int(&eval_tr(&u, &None, &mut Meter::default())),
        want,
        "trampoline: {}",
        show(src)
    );

    let a = anf(&u, &fresh);
    assert!(is_anf(&a), "not in ANF: {}", show(&a));
    assert_eq!(
        int(&eval(&a, &None, &mut Meter::default())),
        want,
        "ANF: {}",
        show(src)
    );

    let plot = plotkin_program(&u, &fresh);
    let one = cps_program(&u, &fresh);
    for (label, p) in [
        ("Plotkin", &plot),
        ("one-pass", &one),
        ("ANF then one-pass", &cps_program(&a, &fresh)),
    ] {
        // CPS passes require unique binders in the OUTPUT too (ANF input may reuse nothing)
        assert!(is_cps(p), "{label} output is not in tail form: {}", show(p));
        assert_eq!(run_cps(p).0, want, "{label}: {}", show(src));
        let mut calls = (0, 0);
        count_calls(p, true, &mut calls);
        assert_eq!(calls.1, 0, "{label}: every call in CPS is a tail call");
    }
    assert_eq!(
        redexes(&one),
        source_redexes(&u),
        "the one-pass transform adds no administrative redex: {}",
        show(src)
    );
    assert!(redexes(&plot) > redexes(&one));

    let cc = close_program(&u);
    let cc_cps = close_program(&one);
    for (label, c) in [("direct", &cc), ("CPS", &cc_cps)] {
        assert!(
            c.check_closed(),
            "closure conversion ({label}) left a free variable"
        );
        assert_eq!(c.run(), want, "closure conversion ({label}): {}", show(src));
    }

    let (lifted, direct) = lift_program(&u);
    *direct_calls += direct;
    assert!(lifted.has_no_nested_functions());
    assert_eq!(lifted.run(), want, "lambda lifting: {}", show(src));

    let d = Defun::from_cps(&one);
    assert_eq!(d.run(None).0, want, "defunctionalised: {}", show(src));
    assert_eq!(
        d.run(Some(1)).0,
        want,
        "defunctionalised, state saved and reloaded at every step"
    );
    (
        want,
        [
            size(&u),
            size(&a),
            size(&plot),
            size(&one),
            cc.size(),
            cc_cps.size(),
            lifted.size(),
            d.arms.size(),
        ],
    )
}

pub fn check_free_vars(rng: &mut Rng) -> String {
    let mut out = String::new();
    let (mut terms, mut open) = (0, 0);
    let mut queue: Vec<E> = (0..300).map(|_| random_program(rng)).collect();
    while let Some(e) = queue.pop() {
        let fv = free_vars(&e);
        assert_eq!(fv, free_vars_oracle(&e), "free variables of {}", show(&e));
        terms += 1;
        open += usize::from(!fv.is_empty());
        queue.extend(kids(&e).into_iter().cloned());
    }
    writeln!(out, "== free-variable analysis agrees with the oracle on {terms} subterms ({open} of them open) ==").unwrap();
    assert!(open > 1000);
    out
}

pub fn random_programs(rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut totals = [0usize; 8];
    let (mut direct, mut letrecs) = (0, 0);
    for _ in 0..1500 {
        let p = random_program(rng);
        letrecs += usize::from(show(&p).contains("letrec"));
        let (_, sizes) = all_stages(&p, &mut direct);
        totals.iter_mut().zip(sizes).for_each(|(t, s)| *t += s);
    }
    writeln!(out, "== 1500 random closed programs ({letrecs} with letrec): every stage gives the source result ==").unwrap();
    writeln!(out, "  also checked: ANF shape, CPS tail form, closed code, no nested functions after lifting, save/load at every defun step").unwrap();
    writeln!(
        out,
        "  lambda lifting turned {direct} call sites into direct (allocation-free) calls"
    )
    .unwrap();
    writeln!(out, "  {:<26} {:>10} {:>8}", "stage", "avg nodes", "growth").unwrap();
    for (stage, t) in STAGES.iter().zip(totals) {
        writeln!(
            out,
            "  {stage:<26} {:>10.1} {:>7.2}x",
            t as f64 / 1500.0,
            t as f64 / totals[0] as f64
        )
        .unwrap();
    }
    assert!(
        letrecs > 100 && direct > 0,
        "the sample must exercise recursion and direct calls"
    );
    assert!(
        totals[2] > totals[3],
        "Plotkin output is bigger than one-pass output"
    );
    out
}
