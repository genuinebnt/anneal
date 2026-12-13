//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints
//! what they found.

use clock_sync_and_trace_context::checks;

#[test]
fn cristian_and_ntp_error_is_half_the_asymmetry() {
    checks::demo_cristian_and_ntp();
}

#[test]
fn berkeley_ignores_a_faulty_clock() {
    checks::demo_berkeley();
}

#[test]
fn stepping_goes_backwards_and_slewing_never_does() {
    checks::demo_step_vs_slew();
}

#[test]
fn traceparent_and_tracestate_follow_the_spec() {
    checks::demo_traceparent_validation();
}

#[test]
fn the_hand_built_critical_path_is_known() {
    checks::demo_critical_path_hand_built();
}

#[test]
fn simulated_traces_rebuild_and_their_critical_paths_tile() {
    checks::demo_simulation();
}
