//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report. Each runs on a thread with the stack the checks expect.

use expression_parsing_three_ways::{checks, on_check_stack};

#[test]
fn all_four_parsers_agree_on_the_demo_inputs() {
    let shown = on_check_stack(checks::demo);
    assert!(shown.contains("(a ? b : (c ? d : e))"));
}

#[test]
fn precedence_and_associativity_tables_hold_in_every_method() {
    on_check_stack(checks::check_tables);
}

#[test]
fn every_method_reports_the_same_error_span_and_message() {
    let shown = on_check_stack(checks::check_error_spans);
    assert!(shown.starts_with("error: unexpected `*`"));
}

#[test]
fn recovery_reports_four_errors_and_keeps_two_statements() {
    let report = on_check_stack(checks::check_recovery);
    assert_eq!(report.matches("error: ").count(), 4);
    assert!(report.ends_with("recovered statements: [\"(1 + 2)\", \"(6 ** 7)\"]\n"));
}

#[test]
fn generated_expressions_parse_round_trip_and_evaluate_the_same() {
    let (ok, err) = on_check_stack(|| checks::check_random(5000));
    assert_eq!(ok + err, 5000);
    assert!(ok > 1500, "too few successful evaluations to be meaningful");
}

#[test]
fn mutated_strings_never_panic_and_fail_the_same_way() {
    let (total, accepted, rejected) = on_check_stack(|| checks::check_fuzz(5000));
    assert_eq!(total, 20_000);
    assert_eq!(accepted + rejected, total);
}

#[test]
fn hostile_nesting_is_an_error_and_flat_chains_need_no_stack() {
    let line = on_check_stack(checks::check_depth_and_size);
    assert!(line.contains("parsed on a 512 KiB stack"));
}

#[test]
fn the_comparison_table_has_one_row_per_method() {
    let table = on_check_stack(checks::bench);
    for name in expression_parsing_three_ways::METHOD_NAMES {
        assert!(table.contains(&format!("\n{name} ")), "row for {name}");
    }
}
