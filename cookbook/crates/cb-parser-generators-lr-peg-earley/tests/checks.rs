//! Every self-check of the recipe, one test each. The checks print their part of the report (cargo test hides it
//! unless a test fails) and panic when something is wrong.

use parser_generators_lr_peg_earley::checks;

#[test]
fn first_and_follow_of_the_arithmetic_grammar() {
    checks::first_follow();
}

#[test]
fn slr_tables_are_built_and_parse() {
    checks::lr_tables();
}

#[test]
fn precedence_resolves_every_conflict_of_the_ambiguous_grammar() {
    checks::precedence();
}

#[test]
fn conflicts_are_reported_for_grammars_that_are_not_slr() {
    checks::conflicts();
}

#[test]
fn earley_counts_catalan_many_trees() {
    checks::earley_ambiguity();
}

#[test]
fn earley_work_is_cubic_when_ambiguous_and_near_linear_when_not() {
    checks::earley_work();
}

#[test]
fn packrat_is_linear_where_backtracking_is_exponential() {
    checks::peg_packrat();
}

#[test]
fn peg_lookahead_recognises_a_language_that_is_not_context_free() {
    checks::peg_lookahead();
}

#[test]
fn all_engines_agree_with_the_oracles() {
    let a = checks::engines_agree();
    assert_eq!(a.total, 2000);
    assert!(a.peg_missed > 0, "ordered choice misses some palindromes");
    checks::summary(a.peg_missed);
}
