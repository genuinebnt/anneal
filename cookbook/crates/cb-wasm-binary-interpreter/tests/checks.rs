//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use wasm_binary_interpreter::checks;

#[test]
fn leb128_known_vectors_rejections_and_round_trips() {
    assert_eq!(checks::leb_tests(), 15_000);
}

#[test]
fn real_programs_match_rust() {
    // 26 factorials, 500 gcds, 91 iterative and 23 recursive fibs
    assert_eq!(checks::program_tests(), 640);
}

#[test]
fn every_trap_is_reported() {
    checks::trap_tests();
}

#[test]
fn memory_data_segments_globals_start_and_tables() {
    checks::memory_and_table_tests();
}

#[test]
fn ill_typed_modules_are_rejected_with_the_expected_diagnostic() {
    assert_eq!(checks::validation_tests(), 17);
}

#[test]
fn random_expressions_agree_with_rust() {
    let (n, traps) = checks::differential(1500, 0xC0FFEE);
    assert!(n >= 3000 && traps > 0);
}

#[test]
fn fuzzed_modules_never_panic_and_reach_every_stage() {
    let f = checks::fuzz(20_000);
    assert!(f.decoded >= f.valid && f.valid > 0 && f.ran > 0);
    assert!(f.traps <= f.ran);
}
