//! Every self-check of the recipe, one test each. Each check panics when something is wrong and returns the lines the
//! demo binary prints; the tests also look at a number or two in those lines.

use symbolic_execution_smt_lite::checks;

#[test]
fn the_solver_agrees_with_brute_force() {
    let report = checks::test_solver_vs_brute_force();
    assert!(
        report.contains("3000 random constraint sets agree"),
        "{report}"
    );
}

#[test]
fn every_engine_finds_exactly_the_failing_assertions_of_the_suite() {
    let report = checks::test_suite();
    assert_eq!(
        report.lines().count(),
        20,
        "a header, 18 programs and a summary:\n{report}"
    );
    assert!(report.contains("all 12 buggy programs"));
}

#[test]
fn every_engine_agrees_with_exhaustive_execution_on_random_programs() {
    assert!(checks::test_random_programs().contains("random programs: 400"));
}

#[test]
fn merging_tames_path_explosion() {
    let report = checks::demo_path_explosion();
    assert!(report.contains("fork:  256 paths"), "{report}");
}

#[test]
fn concolic_testing_finds_the_needle() {
    assert!(checks::demo_concolic_needle().contains("found on run 3 of 3"));
}

#[test]
fn a_bounded_proof_is_only_as_good_as_its_bound() {
    let report = checks::demo_loop_bound();
    assert!(
        report.contains("bound 12: bug found true  bound hits 0"),
        "{report}"
    );
}
