//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. Each prints its section of the report (captured here) and panics with a message when something is wrong.

use plan_cache_multiplan_trial::checks;

#[test]
fn fingerprints_ignore_literals_and_conjunct_order_but_not_operators_or_hints() {
    checks::section_fingerprints();
}

#[test]
fn cached_plans_give_the_answers_fresh_plans_give() {
    checks::section_cache_correctness();
}

#[test]
fn invalidation_hits_exactly_the_dependent_entries() {
    checks::section_invalidation();
}

#[test]
fn baselines_never_cost_more_than_the_plain_cache() {
    checks::section_baselines();
}

#[test]
fn the_trial_stays_near_the_best_plan_and_beats_biased_statistics() {
    checks::section_trial();
}

#[test]
fn every_udf_strategy_returns_the_same_matches() {
    checks::section_udf();
}

#[test]
fn hints_change_the_plan_not_the_answer() {
    checks::section_hints();
}
