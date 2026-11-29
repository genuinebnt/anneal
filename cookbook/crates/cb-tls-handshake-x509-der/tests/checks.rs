//! Every self-check of the recipe, one test each, bottom up as in the report. The checks live in `src/checks/`,
//! because the demo binary runs them too.

use tls_handshake_x509_der::checks;

#[test]
fn der_known_encodings_strictness_and_random_round_trips() {
    assert!(checks::der_round_trips().contains("2000 random structures round-trip"));
}

#[test]
fn time_and_host_name_rules() {
    assert!(checks::time_and_names().contains("11 wildcard and case rules"));
}

#[test]
fn the_key_schedule_matches_the_rfc_8448_trace() {
    assert!(checks::key_schedule().contains("RFC 8448"));
}

#[test]
fn certificates_are_assembled_and_parsed_back() {
    let lines = checks::certificates();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].contains("(332 / 348 / 384 bytes)"));
    assert!(lines[3].contains("SAN [\"www.example.com\", \"*.example.org\"]"));
}

#[test]
fn every_chain_validation_rule_gives_the_expected_answer() {
    assert!(checks::chain_validation().ends_with("all as expected"));
}

#[test]
fn every_single_bit_corruption_of_the_leaf_is_rejected() {
    assert!(checks::bit_flips().starts_with("-- all 3072 single-bit corruptions"));
}

#[test]
fn handshakes_agree_on_keys_and_fail_on_any_tampering() {
    let lines = checks::handshakes();
    assert_eq!(lines.len(), 9);
    assert!(lines.iter().any(|l| l.contains("720 one-bit tamperings")));
}

#[test]
fn the_decoder_and_parser_never_panic_on_fuzzed_input() {
    assert!(checks::fuzz().contains("0 panics"));
}
