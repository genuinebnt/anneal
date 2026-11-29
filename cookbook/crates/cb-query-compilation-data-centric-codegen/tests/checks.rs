//! Every self-check of the recipe, one test each. The checks live in `src/checks.rs`, because the demo binary runs them
//! too before it prints its report.

use query_compilation_data_centric_codegen::checks;

#[test]
fn three_valued_logic_and_null_safe_folding_hold() {
    checks::semantics_checks();
}

#[test]
fn every_engine_matches_the_oracle_on_500_random_queries() {
    let d = checks::differential(500);
    assert_eq!(d.cases, 500);
    assert!(d.with_join > 125 && d.with_agg > 125 && d.nonempty > 250 && d.folded > 0);
}

#[test]
fn the_harness_catches_an_unsound_fold_and_broken_sources() {
    let m = checks::mutation_checks();
    assert_eq!(m.tried, 3000);
    assert!(m.caught > 0 && m.first_seed >= 1);
    assert_eq!(m.broken_sources_rejected, 3);
}

#[test]
fn ordering_the_conjuncts_saves_work_without_changing_the_answer() {
    let p = checks::predicate_order();
    assert!(p.nodes_ordered * 2 < p.nodes_written);
    assert!(p.evals_ordered < p.evals_written);
}

#[test]
fn dispatch_counts_rank_the_engines_as_the_header_says() {
    let tables = checks::dispatch_table();
    assert_eq!(tables.len(), 2);
    for t in &tables {
        assert_eq!(t.rows.len(), 5, "{}", t.name);
        let (closure_calls, closure_switches) = t.rows[2].1;
        assert!(
            closure_calls > 1.0 && closure_switches == 0.0,
            "closures dispatch by calls only"
        );
    }
}

#[test]
fn every_engine_agrees_on_the_benchmark_queries() {
    // The demo times 1,000,000 rows; agreement does not need that many.
    let blocks = checks::throughput(20_000);
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        blocks[0].speeds.len(),
        6,
        "the filter query also runs the hand-written loop"
    );
    assert_eq!(blocks[1].speeds.len(), 5);
    assert!(blocks.iter().flat_map(|b| &b.speeds).all(|(_, m)| *m > 0.0));
}
