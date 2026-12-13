//! Every self-check of the lab, one test each. The checks live in `src/checks/`, because the binary runs them too and
//! prints their tables. Plan regret needs the learned model, so its test trains it first.

use cardinality_estimation_lab::checks;

#[test]
fn the_schema_builds_with_its_six_tables() {
    checks::build_lab();
}

#[test]
fn wander_join_is_unbiased() {
    checks::check_wander_unbiased(&checks::build_lab());
}

#[test]
fn independence_loses_on_correlated_queries_and_compounds_with_joins() {
    checks::check_qerror(&checks::build_lab());
}

#[test]
fn true_cardinalities_pick_the_optimal_plan_and_no_estimator_beats_them() {
    let lab = checks::build_lab();
    let model = checks::check_qerror(&lab);
    checks::check_plan_regret(&lab, &model);
}
