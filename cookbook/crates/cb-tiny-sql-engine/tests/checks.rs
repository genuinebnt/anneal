//! Every self-check of the capstone, one test each. The checks live in `src/checks.rs`, because the binary runs them
//! too after its demo.

use tiny_sql_engine::checks;

#[test]
fn hand_checked_queries_give_exact_results() {
    checks::hand_checked();
}

#[test]
fn errors_are_values_with_the_right_kind_and_span() {
    checks::error_cases();
}

#[test]
fn each_fixed_bug_stays_fixed() {
    checks::regression_checks();
}

#[test]
fn random_tables_agree_with_the_oracle_first_seed() {
    checks::property_tests(0x5EED_C0DE, 400);
}

#[test]
fn random_tables_agree_with_the_oracle_second_seed() {
    checks::property_tests(0xDEAD_BEEF_1234_5678, 400);
}
