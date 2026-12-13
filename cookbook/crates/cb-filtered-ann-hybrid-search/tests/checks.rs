//! Every self-check of the old single file, one test per part. The checks live in `src/checks/`, because the binary
//! runs them too and prints their tables. Each part seeds its own generator, so a test runs exactly what the binary
//! runs. Part 1 builds a 30,000-vector graph, so it takes a few seconds in release.

use filtered_ann_hybrid_search::checks;

#[test]
fn filtered_plans_respect_the_filter_and_the_planner_beats_each_reliable_fixed_plan_on_average() {
    checks::part_filtered();
}

#[test]
fn bm25_matches_its_oracle_and_rrf_beats_both_retrievers() {
    checks::part_hybrid();
}
