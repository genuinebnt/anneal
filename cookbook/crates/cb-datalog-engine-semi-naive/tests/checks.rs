//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use datalog_engine_semi_naive::checks;

#[test]
fn the_worked_programs_give_the_asserted_answers() {
    let e = checks::examples();
    assert_eq!(e.path_facts, 13);
    assert!(
        !e.path_indexes.is_empty(),
        "the join plans asked for at least one index"
    );
}

#[test]
fn bad_programs_are_rejected_for_the_right_reason() {
    checks::rejections();
}

#[test]
fn naive_semi_naive_and_the_oracle_agree_on_random_programs() {
    let r = checks::random_programs();
    assert!(r.with_neg > 0 && r.with_agg > 0);
    assert!(r.semi_work <= r.naive_work);
    assert!(r.magic_ok > 50);
}

#[test]
fn semi_naive_and_magic_sets_save_work_on_a_long_chain() {
    let w = checks::work_saved();
    assert_eq!(w.rows.len(), 4);
    assert_eq!(w.answers, 10);
    assert!(w.derived_magic * 10 < w.derived_full);
}
