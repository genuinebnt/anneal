//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. The binary threads one generator through several checks in a fixed order; here each test starts its own, and
//! the checks hold for every seed.

use join_enumeration_dpccp_dphyp::{Rng, checks};

#[test]
fn every_exact_algorithm_finds_the_same_optimum_and_the_same_pairs() {
    let totals = checks::check_equivalence();
    assert_eq!(totals.iter().map(|t| t[0]).sum::<u64>(), 2000);
    assert_eq!(checks::shape_name(0), "Chain");
}

#[test]
fn dpccp_pair_counts_match_the_closed_forms() {
    checks::check_closed_forms(&mut Rng::new(99));
    assert_eq!(
        (
            checks::closed_form_chain(4),
            checks::closed_form_star(4),
            checks::closed_form_clique(4)
        ),
        (10, 12, 25)
    );
}

#[test]
fn dphyp_is_exact_on_random_hypergraphs() {
    let (planned, impossible) = checks::check_hypergraphs();
    assert_eq!(planned + impossible, 600);
}

#[test]
fn no_heuristic_beats_the_optimum() {
    checks::check_heuristics(&mut Rng::new(5));
}

#[test]
fn the_demos_and_tables_run() {
    let mut rng = Rng::new(99);
    checks::demo_plan();
    checks::demo_hyper();
    checks::counts_table(&mut rng, 8);
    checks::quality_table(&mut rng);
}

#[test]
fn every_heuristic_plans_the_large_queries() {
    checks::large_table(&mut Rng::new(99));
}
