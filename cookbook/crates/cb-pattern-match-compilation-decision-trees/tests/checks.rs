//! Every self-check of the recipe, one test each. The random check uses the report's seed, so it also pins the
//! report's numbers.

use pattern_match_compilation_decision_trees::checks::{self, Rng, SEED};

#[test]
fn range_and_guard_warnings_match_rustc() {
    let text = checks::diagnostics_demo();
    assert!(
        text.contains("not covered: 10..=19, unreachable arms: [2]"),
        "{text}"
    );
    assert!(
        text.contains("not covered: Some(_), unreachable arms: []"),
        "{text}"
    );
}

#[test]
fn classic_matrices_show_the_exponential_tree_and_the_linear_automaton() {
    let text = checks::classic_examples();
    assert!(text.contains("tree nodes   509   DAG nodes   22"), "{text}");
    assert!(text.contains("tree nodes    43   DAG nodes   30"), "{text}");
}

#[test]
fn red_black_balance_compiles_and_is_exhaustive() {
    let text = checks::red_black_balance();
    assert!(text.contains("checked on 723 trees"), "{text}");
    assert!(text.contains("pattern `Leaf` not covered"), "{text}");
}

#[test]
fn every_compiler_equals_the_naive_matcher_on_random_matches() {
    let text = checks::random_differential(&mut Rng::new(SEED));
    assert!(
        text.contains("3000 random matches, 336860 (match, value) pairs"),
        "{text}"
    );
    assert!(
        text.contains("2028 exhaustive, 5829 redundant arms, 2223 guarded arms"),
        "{text}"
    );
}

#[test]
fn another_seed_passes_too() {
    let text = checks::random_differential(&mut Rng::new(0x1234_5678_9ABC_DEF1));
    assert!(text.contains("all equal the naive matcher"), "{text}");
}
