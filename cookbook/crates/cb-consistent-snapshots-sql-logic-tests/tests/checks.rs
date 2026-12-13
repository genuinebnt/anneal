//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use consistent_snapshots_sql_logic_tests::checks;

#[test]
fn the_shared_evaluator_follows_the_sql_truth_tables() {
    checks::oracle_blind_spot();
}

#[test]
fn queries_survive_print_and_parse() {
    checks::parser();
}

#[test]
fn scripts_pass_and_a_generated_corpus_catches_both_bugs() {
    let s = checks::scripts();
    assert!(s.hashed > 20);
    assert_eq!(s.caught.len(), 2);
    assert!(s.caught.iter().all(|(_, n)| *n > 0));
}

#[test]
fn the_correct_engine_passes_every_oracle() {
    assert!(checks::correct_engine() > 1000);
}

#[test]
fn every_oracle_finds_every_bug_and_the_repro_is_tiny() {
    let lines = checks::find_and_reduce();
    assert_eq!(lines.len(), 6, "two bugs times three oracles");
    assert!(lines.iter().all(|l| l.rows_after <= 2 && l.pred_after <= 4));
    assert_eq!(lines.iter().filter(|l| l.repro.is_some()).count(), 2);
}

#[test]
fn coverage_guidance_reaches_more_features() {
    let (guided, unguided) = checks::coverage_guidance();
    assert!(guided > unguided);
}
