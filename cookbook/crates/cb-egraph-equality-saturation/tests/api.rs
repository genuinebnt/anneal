//! The public API, used the way a reader would: build an e-graph, saturate it, extract the cheapest term.

use egraph_equality_saturation::{
    EGraph, Limits, Stop, cost_weighted, extract, finite_rules, full_rules, optimise, parse_term,
    run, term_cost,
};

fn limits() -> Limits {
    Limits {
        iters: 10,
        nodes: 5000,
        match_limit: 200,
        backoff: true,
    }
}

#[test]
fn optimise_finds_a_cheaper_equal_term() {
    let t = parse_term("(+ (* a b) (* a c))");
    let (out, report, ..) = optimise(&t, &full_rules(), &limits(), &cost_weighted);
    assert_eq!(out.to_string(), "(* a (+ b c))");
    assert!(term_cost(&out, &cost_weighted) < term_cost(&t, &cost_weighted));
    assert!(report.iters >= 1);
    let env = [3, 5, 7, 0, 0, 0, 0, 0];
    assert_eq!(t.eval(&env), out.eval(&env));
}

#[test]
fn the_steps_one_at_a_time() {
    let mut eg = EGraph::default();
    let root = eg.add_term(&parse_term("(+ (- x x) (* y 1))"));
    eg.rebuild();
    let report = run(&mut eg, &finite_rules(), &limits());
    assert_eq!(report.stop, Stop::Saturated);
    let (cost, best) = extract(&eg, root, &cost_weighted);
    assert_eq!(best.to_string(), "y");
    assert_eq!(cost, 1);
}

#[test]
fn a_merge_you_assert_is_used_after_rebuild() {
    let mut eg = EGraph::default();
    let slow = eg.add_term(&parse_term("(* z 8)"));
    let fast = eg.add_term(&parse_term("(<< z 3)"));
    eg.merge(slow, fast);
    eg.rebuild();
    assert_eq!(eg.find(slow), eg.find(fast));
    let (_, best) = extract(&eg, slow, &cost_weighted);
    assert_eq!(best.to_string(), "(<< z 3)");
    assert!(best.size() == 3 && eg.num_nodes() >= 4);
}
