//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints
//! what they found.

use api_gateway_service_discovery::checks;

#[test]
fn the_trie_router_matches_the_linear_scan_oracle() {
    checks::routing_test();
}

#[test]
fn a_forwarded_budget_never_exceeds_what_the_client_has_left() {
    checks::deadline_test();
}

#[test]
fn the_registry_acts_exactly_at_its_thresholds() {
    checks::registry_test();
}

#[test]
fn p2c_beats_random_and_rendezvous_hashing_moves_only_lost_keys() {
    checks::balancing_test();
}

#[test]
fn the_breaker_opens_and_closes_exactly_and_ignores_stale_results() {
    checks::breaker_exact();
}

#[test]
fn the_retry_budget_holds_after_every_event() {
    checks::retry_budget_test();
}

#[test]
fn hedging_after_p95_cuts_p99_for_about_five_percent_more_load() {
    checks::hedging_test();
}

#[test]
fn the_gateway_keeps_its_slo_invariants_under_failure_injection() {
    checks::gateway_test();
}
