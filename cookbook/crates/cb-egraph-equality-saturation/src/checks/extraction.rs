//! Check 3: the tree extractor equals a layered oracle; the greedy DAG extractor is never below the exhaustive
//! optimum; a hand-built e-graph separates the two cost models.

use std::fmt::Write as _;

use crate::checks::{Rng, gen_term};
use crate::dag::{Choice, dag_cost, dag_optimal, extract_dag_greedy, term_of_choice};
use crate::egraph::EGraph;
use crate::extract::{
    best_choices, cost_weighted, extract, min_cost_by_depth, optimise, term_cost,
};
use crate::lang::parse_term;
use crate::rules::finite_rules;
use crate::saturate::Limits;

pub fn test_extraction_oracle() -> String {
    let mut report = String::new();
    let mut rng = Rng(0x0dd_ba11_cafe);
    let rules = finite_rules();
    let lim = Limits {
        iters: 6,
        nodes: 400,
        match_limit: 100,
        backoff: true,
    };
    let mut checked = 0;
    for i in 0..150 {
        let t = gen_term(&mut rng, 2 + (i % 2));
        let (out, _, eg, root) = optimise(&t, &rules, &lim, &cost_weighted);
        let (c, _) = extract(&eg, root, &cost_weighted);
        assert_eq!(
            c,
            min_cost_by_depth(&eg, root, &cost_weighted),
            "extractor not optimal for {t}"
        );
        assert_eq!(c, term_cost(&out, &cost_weighted));
        assert!(
            c <= term_cost(&t, &cost_weighted),
            "extraction must never be worse than the input"
        );
        checked += 1;
    }
    writeln!(
        report,
        "extraction: bottom-up DP equals the depth-indexed enumeration oracle on {checked} e-graphs"
    )
    .unwrap();
    report
}

pub fn test_dag_extraction() -> String {
    let mut report = String::new();
    let mut rng = Rng(0xda9_5eed);
    let rules = finite_rules();
    let lim = Limits {
        iters: 6,
        nodes: 200,
        match_limit: 100,
        backoff: true,
    };
    let (mut checked, mut greedy_opt, mut tree_opt) = (0, 0, 0);
    while checked < 300 {
        let t = gen_term(&mut rng, 3);
        let (tree_term, _, eg, root) = optimise(&t, &rules, &lim, &cost_weighted);
        // keep the exhaustive search affordable
        let combos = eg
            .classes
            .values()
            .fold(1u64, |p, c| p.saturating_mul(c.nodes.len() as u64));
        if combos > 20_000 {
            continue;
        }
        let optimum = dag_optimal(&eg, root, &cost_weighted);
        let (greedy, choice) = extract_dag_greedy(&eg, root, &cost_weighted);
        assert_eq!(dag_cost(&eg, &choice, root, &cost_weighted), Some(greedy));
        let tree_choice: Choice = best_choices(&eg, &cost_weighted)
            .into_iter()
            .map(|(c, (_, n))| (c, n))
            .collect();
        let tree_as_dag = dag_cost(&eg, &tree_choice, root, &cost_weighted)
            .expect("tree-optimal choices are acyclic");
        assert!(
            greedy >= optimum && tree_as_dag >= optimum,
            "something beat the exhaustive optimum on {t}"
        );
        assert!(
            optimum <= term_cost(&tree_term, &cost_weighted),
            "sharing can only lower the cost"
        );
        let out = term_of_choice(&eg, &choice, root);
        for _ in 0..8 {
            let env: Vec<i64> = (0..3).map(|_| rng.small()).collect();
            assert_eq!(
                t.eval(&env),
                out.eval(&env),
                "DAG extraction changed the meaning: {t} -> {out}"
            );
        }
        greedy_opt += usize::from(greedy == optimum);
        tree_opt += usize::from(tree_as_dag == optimum);
        checked += 1;
    }
    writeln!(report,
        "dag extraction: {checked} e-graphs vs exhaustive optimum: greedy-dag optimal on {greedy_opt}, tree-DP choices (costed as a DAG) on {tree_opt}"
    ).unwrap();

    // Hand-built e-graph where the two cost models disagree. The final merge stands for an equality some rule proved;
    // only the costs matter here.
    let mut eg = EGraph::default();
    let shared = eg.add_term(&parse_term("(+ (* (* a b) c) (* (* a b) c))"));
    let flat = eg.add_term(&parse_term("(+ (* x y) (+ (* z d) (* w a)))"));
    eg.merge(shared, flat);
    eg.rebuild();
    let (tree_cost, tree_term) = extract(&eg, shared, &cost_weighted);
    let (dcost, choice) = extract_dag_greedy(&eg, shared, &cost_weighted);
    let dterm = term_of_choice(&eg, &choice, shared);
    writeln!(
        report,
        "  tree DP picks   {tree_term}  (tree cost {tree_cost})"
    )
    .unwrap();
    writeln!(
        report,
        "  greedy DAG picks {dterm}  (dag cost {dcost}, tree cost {})",
        term_cost(&dterm, &cost_weighted)
    )
    .unwrap();
    assert_eq!(tree_term, parse_term("(+ (* x y) (+ (* z d) (* w a)))"));
    assert_eq!(dterm, parse_term("(+ (* (* a b) c) (* (* a b) c))"));
    assert_eq!(dcost, dag_optimal(&eg, shared, &cost_weighted));
    assert!(dcost < tree_cost && term_cost(&dterm, &cost_weighted) > tree_cost);
    report
}
