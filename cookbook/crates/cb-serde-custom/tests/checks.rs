//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too. Each check seeds its own generator, so the order does not matter.

use serde_custom::checks;

#[test]
fn hand_written_impls_round_trip_and_explain_their_errors() {
    checks::custom_impls_demo();
}

#[test]
fn every_attribute_does_what_it_says() {
    checks::attributes_demo();
}

#[test]
fn borrowed_fields_point_into_the_input() {
    checks::borrowed_demo();
}

#[test]
fn seeds_intern_strings_and_check_the_schema() {
    checks::seed_demo();
}

#[test]
fn the_tiny_format_round_trips_nested_values_smaller_than_json() {
    checks::format_demo();
}

#[test]
fn malformed_input_is_an_error_never_a_panic() {
    checks::fuzz_demo();
}
