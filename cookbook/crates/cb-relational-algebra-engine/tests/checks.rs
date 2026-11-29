//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. Each prints its part of the report (captured here) and panics with a message when something is wrong.

use relational_algebra_engine::checks;

#[test]
fn the_type_checker_accepts_well_typed_and_rejects_ill_typed_predicates() {
    checks::type_test();
}

#[test]
fn bags_and_sets_differ_where_the_header_says() {
    checks::set_vs_bag();
}

#[test]
fn every_operator_matches_its_naive_oracle() {
    checks::operator_test();
}

#[test]
fn every_rewrite_preserves_the_bag_result() {
    checks::rewrite_test();
}

#[test]
fn the_optimizer_turns_cross_products_into_joins_and_saves_work() {
    checks::optimizer_demo();
}
