//! Every self-check of the capstone, one test each. The checks themselves live in `src/checks.rs`, because the demo
//! binary runs them too before it prints its report; here each runs on its own thread with the stack the interpreter
//! expects.

use toy_language_interpreter::corpus::{compile_error_cases, suite};
use toy_language_interpreter::{MAX_CALL_DEPTH, checks, on_interpreter_stack};

#[test]
fn hand_written_suite_gives_exact_output_and_errors_on_both_back_ends() {
    let (tree_runs, vm_runs) = on_interpreter_stack(checks::run_suite);
    assert_eq!(tree_runs, suite().len());
    assert_eq!(vm_runs, suite().iter().filter(|c| c.vm).count());
}

#[test]
fn static_diagnostics_are_exact_and_stop_the_run() {
    on_interpreter_stack(checks::check_static_errors);
    assert!(!compile_error_cases().is_empty());
}

#[test]
fn call_depth_and_fuel_limits_hold_on_both_back_ends() {
    on_interpreter_stack(checks::check_limits);
    assert_eq!(
        MAX_CALL_DEPTH, 400,
        "the expected traces in the suite assume this depth"
    );
}

#[test]
fn hostile_source_and_scripts_end_in_errors_not_crashes() {
    assert_eq!(on_interpreter_stack(checks::check_hostile), 8);
}

#[test]
fn generated_programs_behave_the_same_on_both_back_ends() {
    let (with_output, with_error, lines) = on_interpreter_stack(|| checks::check_differential(300));
    assert!(with_output + with_error <= 300);
    assert!(lines > 300, "300 programs of at least a few lines each");
}
