//! Every self-check of the capstone, one test each. The checks live in `src/checks/`, because the binary runs them
//! too. The binary draws all its random input from one generator; here each test starts its own from the same seed,
//! so a test sees different random queries than the binary does, but always the same ones.

use search_engine::checks::{self, Rng, SEED};
use search_engine::{Bm25, Index};

/// The binary's corpus: 300 seeded documents in one segment, and the generator in the state it is in after them.
fn corpus() -> (Rng, Vec<String>, Index) {
    let mut rng = Rng::new(SEED);
    let docs = checks::gen_docs(&mut rng, 300);
    let mut single = Index::new(Bm25::new(1.2, 0.75));
    single.add_segment(&docs);
    (rng, docs, single)
}

#[test]
fn postings_round_trip_through_the_codec() {
    let (mut rng, _, _) = corpus();
    checks::check_codec(&mut rng);
}

#[test]
fn hostile_queries_and_postings_are_errors_not_crashes() {
    checks::check_hostile_input();
}

#[test]
fn bm25_ranks_a_hand_built_corpus_as_expected() {
    checks::hand_built_bm25();
}

#[test]
fn boolean_queries_match_the_oracle() {
    let (mut rng, docs, single) = corpus();
    assert!(checks::check_queries(&single, &docs, &mut rng) > 100);
}

#[test]
fn phrases_match_the_oracle() {
    let (mut rng, docs, single) = corpus();
    assert!(checks::check_phrases(&single, &docs, &mut rng) > 100);
}

#[test]
fn substrings_and_wildcards_match_the_oracle() {
    let (mut rng, docs, single) = corpus();
    let precision = checks::check_substrings(&single, &docs, &mut rng);
    assert!(precision > 0.0 && precision <= 1.0);
}

#[test]
fn ranking_ignores_segmentation_and_merging() {
    let (mut rng, docs, single) = corpus();
    checks::check_segments(&docs, &single, &mut rng);
}

#[test]
fn delta_and_varint_at_least_halve_the_postings() {
    let (_, _, single) = corpus();
    let (packed, plain) = single.posting_sizes();
    assert!(packed * 2 < plain);
}

#[test]
fn the_demo_and_the_final_checks_run() {
    let (_, docs, single) = corpus();
    let lines = checks::demo(&single, &docs);
    assert_eq!(
        lines.len(),
        1 + 4 * 4 + 1,
        "a title, four queries of 1 + 3 lines, a parse error"
    );
    assert_eq!(
        lines.last().unwrap(),
        "parse error example: unexpected end of query"
    );
    checks::check_final(&single);
}
