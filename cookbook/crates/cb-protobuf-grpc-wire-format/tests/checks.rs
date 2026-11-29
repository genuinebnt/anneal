//! Every self-check of the recipe, one test each, in the order of the report. The checks live in `src/checks/`,
//! because the demo binary runs them too.

use protobuf_grpc_wire_format::checks;

#[test]
fn official_encoding_examples_match_byte_for_byte() {
    assert!(checks::official_vectors().contains("match byte for byte"));
}

#[test]
fn random_messages_round_trip_obey_the_merge_law_and_fuzzing_never_panics() {
    assert!(checks::random_and_fuzz().contains("merge law held on 2999 pairs"));
}

#[test]
fn schema_evolution_follows_the_compatibility_rules() {
    assert!(checks::compatibility().contains("reserved numbers enforced"));
}

#[test]
fn grpc_framing_survives_any_chunking() {
    assert!(checks::framing_test().contains("2000 random chunkings"));
}

#[test]
fn streaming_calls_honour_flow_control_trailers_deadlines_and_cancel() {
    assert!(checks::streaming_test().contains("600 calls across 4 streaming modes correct"));
}
