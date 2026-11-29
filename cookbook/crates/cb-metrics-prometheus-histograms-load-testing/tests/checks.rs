//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints
//! what they found.

use metrics_prometheus_histograms_load_testing::checks;

#[test]
fn the_sketch_keeps_its_error_bound_and_buckets_only_the_right_bucket() {
    checks::quantile_bounds_test();
}

#[test]
fn inputs_at_the_edges_are_handled() {
    checks::edge_case_test();
}

#[test]
fn exposition_round_trips_and_the_series_cap_loses_nothing() {
    checks::registry_test();
}

#[test]
fn a_scraped_gauge_misses_a_burst() {
    checks::gauge_sampling_demo();
}

#[test]
fn m_m_c_matches_theory_and_littles_law_holds() {
    checks::queueing_test();
}

#[test]
fn coordinated_omission_hides_the_stall_and_back_filling_errs_low() {
    checks::coordinated_omission_test();
}

#[test]
fn the_knee_moves_with_the_sweep_but_the_slo_capacity_does_not() {
    checks::load_curve_test();
}
