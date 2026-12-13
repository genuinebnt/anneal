//! The two randomised checks: all three implementations agree on 500 random programs (and one-shot mode agrees
//! or refuses), and the four state laws hold in 200 random contexts each.

use crate::checks::handlers::with_state;
use crate::checks::random::{Gen, Scope, random_program};
use crate::checks::{Rng, run_all};
use crate::machine;
use crate::syntax::{parse, show};

pub fn test_agreement(rng: &mut Rng) {
    let (
        mut ok,
        mut unhandled_runs,
        mut budget,
        mut performs,
        mut printed,
        mut multi,
        mut one_shot_same,
    ) = (0, 0, 0, 0, 0, 0, 0);
    for _ in 0..500 {
        let p = random_program(rng);
        let o = run_all(&p);
        performs += o.performs;
        printed += o.log.len();
        match &o.result {
            Ok(_) => ok += 1,
            Err(e) if e.starts_with("unhandled effect") => unhandled_runs += 1,
            Err(e) if e == "perform budget exhausted" => budget += 1,
            Err(e) => panic!(
                "generated programs are well typed, got `{e}` for {}",
                show(&p)
            ),
        }
        // one-shot execution is either identical or stops at the first second resume, having printed a prefix of the same output
        let single = machine::run_with(&p, true).0;
        if single.result == Err("continuation resumed twice".into()) {
            multi += 1;
            assert!(o.log.starts_with(&single.log));
        } else {
            assert_eq!(single, o);
            one_shot_same += 1;
        }
    }
    println!(
        "== 500 random programs: all three implementations agree on result, output and number of performs =="
    );
    println!(
        "  {ok} returned a value, {unhandled_runs} hit an unhandled effect, {budget} hit the perform budget; {performs} performs, {printed} lines printed"
    );
    println!(
        "  one-shot mode: identical on {one_shot_same} programs, rejected a second resume on {multi}"
    );
    assert!(
        ok > 300 && multi > 30 && one_shot_same > 100 && performs > 1000,
        "the sample must exercise both styles"
    );
}

/// The four equations of a single state cell, checked in random surrounding programs.
pub fn test_state_laws(rng: &mut Rng) {
    let laws: [(&str, &str, &str); 4] = [
        (
            "get; put it back = get",
            "(let a (perform get 0) (let _ (perform put a) REST))",
            "(let a (perform get 0) REST)",
        ),
        (
            "put v; get       = put v; v",
            "(let _ (perform put VAL1) (let a (perform get 0) REST))",
            "(let _ (perform put VAL1) (let a VAL1 REST))",
        ),
        (
            "put v; put w     = put w",
            "(let a 0 (let _ (perform put VAL1) (let _ (perform put VAL2) REST)))",
            "(let a 0 (let _ (perform put VAL2) REST))",
        ),
        (
            "get; get         = get once",
            "(let a (perform get 0) (let b (perform get 0) (+ (* 3 b) REST)))",
            "(let a (perform get 0) (let b a (+ (* 3 b) REST)))",
        ),
    ];
    println!("== state laws, each in 200 random contexts ==");
    for (name, lhs, rhs) in laws {
        let mut compared = 0;
        for _ in 0..200 {
            let mut g = Gen {
                rng: &mut *rng,
                fresh: 0,
            };
            // REST may read `a`, uses state, and can contain its own handlers (including multi-shot ones, which see ONE shared store)
            let scope = Scope {
                ints: vec!["a".into()],
                state: true,
                ..Scope::default()
            };
            let rest = g.int(&scope, 4);
            let (v, w, init) = (
                g.rng.below(50).to_string(),
                g.rng.below(50).to_string(),
                g.rng.below(50) as i64,
            );
            let fill = |t: &str| {
                with_state(
                    &t.replace("VAL1", &v)
                        .replace("VAL2", &w)
                        .replace("REST", &rest),
                    init,
                )
            };
            let (l, r) = (run_all(&parse(&fill(lhs))), run_all(&parse(&fill(rhs))));
            // the two sides perform a different NUMBER of ops, so only results and output are compared
            if [&l, &r]
                .iter()
                .all(|o| o.result != Err("perform budget exhausted".into()))
            {
                assert_eq!(
                    (&l.result, &l.log),
                    (&r.result, &r.log),
                    "law `{name}` fails with REST = {rest}"
                );
                compared += 1;
            }
        }
        assert!(
            compared > 180,
            "too few contexts finished within the budget: {compared}"
        );
        println!("  holds in {compared} contexts: {name}");
    }
    // the laws belong to the HANDLER: one that logs every write breaks `put v; put w = put w`
    let logging = |body: &str| {
        format!(
            "((handle {body} (return x (fn s x)) (get u k (fn s ((k s) s))) (put v k (fn s ((k 0) (print v))))) 0)"
        )
    };
    let two = run_all(&parse(&logging("(let _ (perform put 1) (perform put 2))")));
    let one = run_all(&parse(&logging("(perform put 2)")));
    println!(
        "  but not for a handler that prints each write: {:?} vs {:?}",
        two.log, one.log
    );
    assert_ne!(two.log, one.log);
}
