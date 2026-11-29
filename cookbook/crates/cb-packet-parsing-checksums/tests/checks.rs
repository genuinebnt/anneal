//! Every self-check of the recipe, one test each, in the order of the report. The checks live in `src/checks/`,
//! because the demo binary runs them too. The binary threads one seeded generator through the whole report; here each
//! random check starts its own from the same seed, so the cases differ but the properties are the same.

use packet_parsing_checksums::checks::{self, SEED};
use packet_parsing_checksums::corpus::{Rng, scenario};

#[test]
fn checksum_vectors_match_the_rfc_and_a_published_header() {
    assert!(checks::checksum_vectors().contains("0xb861"));
}

#[test]
fn the_incremental_update_matches_a_full_recompute() {
    assert!(checks::incremental_update(&mut Rng::new(SEED)).contains("2000 random headers"));
}

#[test]
fn every_scenario_frame_dissects_and_its_checksums_verify() {
    let (frames, _) = scenario();
    assert!(checks::dissect_scenario(&frames).starts_with("-- dissected 20 scenario frames"));
}

#[test]
fn out_of_order_fragments_with_a_duplicate_reassemble() {
    let (_, whole) = scenario();
    assert!(checks::reassemble_scenario(&whole).contains("3028-byte packet"));
}

#[test]
fn random_datagrams_survive_any_mtu_order_and_duplicates() {
    assert!(checks::reassembly_property(&mut Rng::new(SEED)).contains("400 random datagrams"));
}

#[test]
fn fragment_attacks_are_refused_and_the_table_stays_bounded() {
    assert!(checks::reassembly_attacks().contains("(984 evicted)"));
}

#[test]
fn pcap_files_round_trip_in_all_four_variants() {
    let (frames, _) = scenario();
    assert!(checks::pcap_round_trip(&frames).contains("all four variants"));
}

#[test]
fn the_capture_summary_lists_every_packet_and_three_flows() {
    let (frames, _) = scenario();
    let (lines, capture) = checks::capture_summary(&frames);
    assert_eq!(
        lines.len(),
        1 + 20 + 1 + 1 + 3,
        "header, packets, reassembly, flow header, flows"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("reassembled datagram id 777"))
    );
    assert_eq!(capture.len(), 6059);
}

#[test]
fn fuzzed_packets_and_pcap_files_never_panic() {
    let (frames, _) = scenario();
    let (_, capture) = checks::capture_summary(&frames);
    assert!(checks::fuzz(&mut Rng::new(SEED), &frames, &capture).contains("0 panics"));
}

#[test]
fn the_whole_report_runs_in_order() {
    let mut lines = Vec::new();
    checks::run(&mut |l| lines.push(l.to_string()));
    assert_eq!(lines.len(), 8 + 26);
    assert!(lines.last().unwrap().starts_with("-- fuzz: 30000 packets"));
}
