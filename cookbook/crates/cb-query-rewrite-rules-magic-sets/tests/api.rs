//! The public API, used the way a reader would: look at one demo query before and after rewriting.

use query_rewrite_rules_magic_sets::checks;

#[test]
fn foreign_key_join_elimination_drops_the_parent_table() {
    let demos = checks::rewrite_demos();
    let fk = demos
        .iter()
        .find(|d| d.name.starts_with("foreign-key"))
        .unwrap();
    assert!(fk.before.contains("BASE D") && fk.before.contains("BASE E"));
    assert!(
        !fk.after.contains("BASE D"),
        "D is never read, so the join is dropped:\n{}",
        fk.after
    );
    assert!(fk.work_after < fk.work_before);
    assert!(fk.fired.contains(&("fk_join_elim", 1)));
}

#[test]
fn a_contradiction_empties_the_box_so_nothing_is_scanned() {
    let demos = checks::rewrite_demos();
    let c = demos
        .iter()
        .find(|d| d.name.starts_with("contradiction"))
        .unwrap();
    assert_eq!(c.rows, 0);
    assert!(c.after.contains("WHERE FALSE"));
    assert_eq!(c.work_after, 0);
}
