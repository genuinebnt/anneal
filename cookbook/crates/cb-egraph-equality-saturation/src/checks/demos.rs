//! The four demos: arithmetic identities, tensor-like factoring, Horner's rule, and the AC explosion that the
//! backoff scheduler holds down. Each asserts what it shows.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::egraph::EGraph;
use crate::extract::{
    best_choices, cost_size, cost_weighted, dag_size, extract, optimise, term_cost,
};
use crate::lang::{Op, Term, parse_term};
use crate::rules::{Rewrite, full_rules};
use crate::saturate::{Limits, run};

fn show(
    report: &mut String,
    label: &str,
    src: &str,
    rules: &[Rewrite],
    lim: &Limits,
    cost: &dyn Fn(Op) -> u64,
) -> (Term, Term) {
    let t = parse_term(src);
    let (out, rep, eg, root) = optimise(&t, rules, lim, cost);
    let mut rng = Rng(77);
    for _ in 0..200 {
        let env: Vec<i64> = (0..8).map(|_| rng.small()).collect();
        assert_eq!(
            t.eval(&env),
            out.eval(&env),
            "{label}: extracted term is not equivalent"
        );
    }
    let best = best_choices(&eg, cost);
    writeln!(report,
        "  {label}: {} (cost {})  =>  {} (cost {}), {:?} after {} iters, {} e-nodes / {} classes, dag size {}",
        t,
        term_cost(&t, cost),
        out,
        term_cost(&out, cost),
        rep.stop,
        rep.iters,
        eg.num_nodes(),
        eg.classes.len(),
        dag_size(&eg, &best, root)
    ).unwrap();
    (t, out)
}

pub fn demo_arithmetic() -> String {
    let mut report = String::new();
    writeln!(report, "demo 1: arithmetic simplification (size cost)").unwrap();
    let lim = Limits {
        iters: 12,
        nodes: 3000,
        match_limit: 200,
        backoff: true,
    };
    let (_, o) = show(
        &mut report,
        "identities",
        "(+ (* x 1) (* 0 y))",
        &full_rules(),
        &lim,
        &cost_size,
    );
    assert_eq!(o.to_string(), "x");
    let (_, o) = show(
        &mut report,
        "const fold",
        "(* (+ 1 1) (- 5 3))",
        &full_rules(),
        &lim,
        &cost_size,
    );
    assert_eq!(o.to_string(), "4"); // folding is an analysis: no rule mentions it
    let (_, o) = show(
        &mut report,
        "cancel",
        "(+ (- x x) (* (+ y 0) 1))",
        &full_rules(),
        &lim,
        &cost_size,
    );
    assert_eq!(o.to_string(), "y");
    report
}

pub fn demo_tensor_like() -> String {
    let mut report = String::new();
    writeln!(report,
        "demo 2: tensor-expression-like factoring (A*B + A*C = A*(B+C), Mul is 'a matmul' and costs 10)"
    ).unwrap();
    let lim = Limits {
        iters: 8,
        nodes: 3000,
        match_limit: 200,
        backoff: true,
    };
    let (t, o) = show(
        &mut report,
        "matmul",
        "(+ (* a b) (* a c))",
        &full_rules(),
        &lim,
        &cost_weighted,
    );
    assert!(term_cost(&o, &cost_weighted) < term_cost(&t, &cost_weighted));
    assert_eq!(o.size(), 5);
    let (_, o) = show(
        &mut report,
        "shared factor",
        "(+ (+ (* a b) (* a c)) (* a x))",
        &full_rules(),
        &lim,
        &cost_weighted,
    );
    assert_eq!(
        term_cost(&o, &cost_weighted),
        10 + 1 + 2 + 2 + 3,
        "one multiplication should remain"
    );
    report
}

pub fn demo_horner() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "demo 3: rediscovering Horner's rule (3 multiplications -> 2) and strength reduction"
    )
    .unwrap();
    let lim = Limits {
        iters: 10,
        nodes: 6000,
        match_limit: 300,
        backoff: true,
    };
    let poly = "(+ (+ (* (* a x) x) (* b x)) c)";
    let t = parse_term(poly);
    let mut eg = EGraph::default();
    let root = eg.add_term(&t);
    eg.rebuild();
    let rep = run(&mut eg, &full_rules(), &lim);
    let (c, out) = extract(&eg, root, &cost_weighted);
    let mut rng = Rng(0x40_12e5);
    for _ in 0..200 {
        let env: Vec<i64> = (0..8).map(|_| rng.small()).collect();
        assert_eq!(t.eval(&env), out.eval(&env));
    }
    let muls = |t: &Term| {
        fn go(t: &Term) -> usize {
            usize::from(t.op == Op::Mul) + t.kids.iter().map(go).sum::<usize>()
        }
        go(t)
    };
    writeln!(
        report,
        "  {t}  (muls {}, cost {})\n  => {out}  (muls {}, cost {c})  stop {:?}",
        muls(&t),
        term_cost(&t, &cost_weighted),
        muls(&out),
        rep.stop
    )
    .unwrap();
    assert_eq!(muls(&t), 3);
    assert!(muls(&out) <= 2, "Horner form has two multiplications");
    writeln!(
        report,
        "  e-graph growth (nodes, classes) per iteration: {:?}",
        rep.history
    )
    .unwrap();
    let _ = show(
        &mut report,
        "strength",
        "(* (+ x 0) 2)",
        &full_rules(),
        &lim,
        &cost_weighted,
    );
    report
}

/// Associativity + commutativity over a 7-term sum: the e-graph must eventually hold every subset and every split.
pub fn demo_explosion() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "demo 4: AC explosion on a 7-variable sum, e-graph growth (nodes, classes) per iteration"
    )
    .unwrap();
    let t = parse_term("(+ x (+ y (+ z (+ a (+ b (+ c d))))))");
    let mut finals = vec![];
    for backoff in [false, true] {
        let mut eg = EGraph::default();
        let root = eg.add_term(&t);
        eg.rebuild();
        let rep = run(
            &mut eg,
            &full_rules(),
            &Limits {
                iters: 6,
                nodes: 4000,
                match_limit: 40,
                backoff,
            },
        );
        eg.check_invariants();
        let (_, out) = extract(&eg, root, &cost_weighted);
        let env: Vec<i64> = (1..=8).map(|i| i * 1_000_003).collect();
        assert_eq!(t.eval(&env), out.eval(&env));
        let name = if backoff {
            "backoff scheduler"
        } else {
            "no scheduler     "
        };
        writeln!(
            report,
            "  {name}: {:?}  stop {:?} after {} iters",
            rep.history, rep.stop, rep.iters
        )
        .unwrap();
        finals.push(eg.num_nodes());
    }
    assert!(
        finals[1] * 2 < finals[0],
        "the scheduler should hold growth down: {finals:?}"
    );
    report
}
