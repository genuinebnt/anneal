//! Every self-check of the recipe, one test each. The binary runs the same functions in this order and prints what
//! they return; each one panics with the failing seed if a property breaks.

use stream_processing_windows::checks;

#[test]
fn assigners_session_retraction_and_the_idempotent_commit() {
    let r = checks::assigners_and_session_retraction();
    assert!(r.ends_with("idempotent commit: ok\n"), "{r}");
}

#[test]
fn event_time_windows_do_not_depend_on_the_schedule() {
    let r = checks::event_vs_processing_time();
    assert!(r.contains("identical in both: true"), "{r}");
}

#[test]
fn within_the_bound_streaming_equals_batch_under_crashes() {
    let r = checks::in_bounds();
    assert!(
        r.starts_with("1000 random streams with disorder <= B + L"),
        "{r}"
    );
    assert!(
        r.contains("late side output 0, dropped (record, window) pairs 0"),
        "{r}"
    );
}

#[test]
fn beyond_the_bound_drops_match_the_trace_oracle() {
    let r = checks::out_of_bounds();
    assert!(
        r.contains("drops and side output match the trace oracle"),
        "{r}"
    );
}

#[test]
fn the_two_broken_protocols_are_caught() {
    let r = checks::mutations();
    for mode in ["ExactlyOnce", "NoAlignment", "ImmediateSink"] {
        assert!(r.contains(mode), "{r}");
    }
}

#[test]
fn the_interval_join_equals_a_nested_loop() {
    let r = checks::interval_join();
    assert!(r.contains("== nested loop over accepted records"), "{r}");
}

#[test]
fn a_larger_watermark_bound_drops_less_and_fires_later() {
    let r = checks::latency_completeness();
    assert!(r.contains("the watermark trade-off"), "{r}");
}

#[test]
fn bounded_channels_stall_sources_but_never_change_results() {
    let r = checks::backpressure();
    assert!(r.contains("backpressure"), "{r}");
}
