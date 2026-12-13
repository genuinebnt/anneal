//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints what they found. The four model checks share one generator, so each runs the ones before it first.

use linear_programming_simplex::checks::{self, ModelCounts};

#[test]
fn basics_optimum_shadow_prices_unbounded_infeasible_phase_one() {
    checks::demo_basics();
}

#[test]
fn beales_example_cycles_under_dantzig_and_not_under_bland() {
    checks::demo_cycling();
}

#[test]
fn random_lps_match_vertex_enumeration_with_every_certificate() {
    checks::random_verification();
}

#[test]
fn the_diet_problem_and_its_shadow_prices() {
    checks::diet();
}

#[test]
fn max_flow_as_an_lp_matches_edmonds_karp() {
    checks::run_models_through(1);
}

#[test]
fn the_bipartite_matching_lp_is_integral() {
    checks::run_models_through(2);
}

#[test]
fn knapsack_branch_and_bound_matches_the_dp() {
    checks::run_models_through(3);
}

#[test]
fn assignment_branch_and_bound_needs_no_branching() {
    checks::run_models_through(4);
}

/// The binary's exact run of the seeded models: the counts it prints.
#[test]
fn the_binary_run_prints_these_counts() {
    assert_eq!(
        checks::run_models_through(4),
        ModelCounts {
            flow_edges: 2282,
            bnb_nodes: 3244,
            brute_subsets: 68_384,
        }
    );
}
