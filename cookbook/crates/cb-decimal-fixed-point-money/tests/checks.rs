//! Every check of the recipe, one test each, in the order of the report. The checks live in `src/checks/`, because
//! the binary runs them too. The binary threads one seeded generator through the random checks; here each random check
//! starts its own from the same seed, so the cases differ but the properties are the same. The last test runs the
//! binary's exact sequence and pins the numbers it prints.

use decimal_fixed_point_money::checks::{self, Rng, SEED};

#[test]
fn div_round_matches_the_reference_on_every_small_case() {
    let lines = checks::exhaustive_rounding();
    assert!(lines[0].starts_with("rounding: 14520 (n, d, mode) cases"));
    assert_eq!(lines.len(), 8, "the count, the table header and six ties");
}

#[test]
fn half_up_is_biased_on_ties_and_half_even_is_not() {
    assert!(checks::tie_bias()[0].ends_with("(bias +500), half-even 500000 (bias 0)"));
}

#[test]
fn allocation_sums_exactly_and_naive_rounding_does_not() {
    assert!(
        checks::check_allocation(&mut Rng::new(SEED))[0]
            .starts_with("allocate: 3000 random splits")
    );
}

#[test]
fn exact_decimal_arithmetic_is_associative_and_round_trips() {
    assert!(
        checks::check_decimal(&mut Rng::new(SEED))[0].starts_with("decimal: 3000 random triples")
    );
}

#[test]
fn where_you_round_changes_the_result() {
    assert_eq!(checks::check_pitfalls(&mut Rng::new(SEED)).len(), 5);
}

#[test]
fn every_amount_survives_format_and_parse() {
    assert!(
        checks::check_formatting(&mut Rng::new(SEED))[0]
            .starts_with("format/parse: 3000 random amounts")
    );
}

#[test]
fn the_ledger_always_balances() {
    assert!(checks::check_ledger(&mut Rng::new(SEED))[0].ends_with("sum of balances always 0"));
}

#[test]
fn the_binary_run_prints_the_same_numbers() {
    let mut lines = Vec::new();
    checks::run(&mut |l| lines.push(l.to_string()));
    assert_eq!(lines.len(), 18);
    let has = |s: &str| lines.iter().any(|l| l.contains(s));
    assert!(has(
        "naive rounding of each share missed the total in 729/3000 cases"
    ));
    assert!(has("2488 triples gave different results"));
    assert!(has("differ in 1134/3000 random baskets (max gap 2 cents)"));
    assert!(has("disagrees with decimal half-up on 35/5000"));
    assert!(has(
        "2012 posted, 490 unbalanced entries rejected, 190 overflows rejected atomically"
    ));
}
