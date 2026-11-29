//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use tsm_time_series_engine::Rng;
use tsm_time_series_engine::checks::{self, POSTINGS_PAIRS, SEED};

#[test]
fn the_regex_is_anchored_and_an_absent_label_is_empty() {
    checks::regex_and_matchers();
}

#[test]
fn postings_algebra_matches_btreeset() {
    assert_eq!(checks::postings(&mut Rng::new(SEED)), POSTINGS_PAIRS);
}

#[test]
fn chunks_round_trip_and_regular_samples_compress() {
    let bytes = checks::chunk_codec(&mut Rng::new(SEED));
    assert!(bytes < 2200, "{bytes} bytes for 1000 samples");
}

#[test]
fn rate_staleness_and_the_retention_floor_behave_like_prometheus() {
    checks::semantics();
}

#[test]
fn a_narrow_query_reads_only_the_blocks_it_overlaps() {
    assert_eq!(checks::block_pruning(), (2, 20));
}

#[test]
fn series_multiply_across_labels_and_the_limit_holds() {
    let c = checks::cardinality();
    let series: Vec<usize> = c.steps.iter().map(|s| s.series).collect();
    assert_eq!(series, [400, 800, 1190]);
    assert_eq!(c.per_label[0], ("user_id".to_string(), 400));
}

#[test]
fn galloping_beats_a_linear_merge_on_skewed_lists() {
    let rows = checks::gallop();
    assert_eq!(rows.len(), 4);
    assert!(rows[0].probes * 1000 < rows[0].linear);
    assert!(rows.iter().all(|r| r.probes <= r.linear));
}

#[test]
fn random_workloads_with_crashes_match_the_oracle() {
    let w = checks::workloads();
    assert!(w.ooo > 1000);
}
