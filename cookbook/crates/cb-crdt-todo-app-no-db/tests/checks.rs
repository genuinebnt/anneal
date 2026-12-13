//! Every self-check of the recipe, one test each. The binary runs the same functions in this order and prints what
//! they return; each one panics with the list ordering and the seed if a property breaks.

use crdt_todo_app_no_db::checks;

#[test]
fn a_causally_later_event_has_a_bigger_hlc_on_a_lagging_clock() {
    assert!(checks::hlc().contains("(still larger)"));
}

#[test]
fn add_wins_keeps_an_edited_item_and_remove_wins_deletes_it() {
    let r = checks::add_wins_vs_remove_wins();
    assert!(
        r.contains("AddWins: concurrent delete + edit -> item SURVIVES"),
        "{r}"
    );
    assert!(
        r.contains("RemoveWins: concurrent delete + edit -> item is DELETED"),
        "{r}"
    );
}

#[test]
fn the_done_register_keeps_both_values_and_the_counter_counts_events() {
    let r = checks::done_register_and_counter();
    assert!(r.contains("completion-event counter=2"), "{r}");
}

#[test]
fn snapshots_round_trip_and_detect_corruption() {
    assert!(checks::snapshot().contains("round trip, corruption and truncation checks OK"));
}

#[test]
fn a_tombstone_waits_until_its_purge_is_stable() {
    assert!(checks::gc_race().contains("RGA, Logoot, Fugue"));
}

#[test]
fn every_ordering_converges_on_random_lossy_schedules() {
    let r = checks::strong_eventual_consistency();
    for name in ["RGA", "Logoot", "Fugue"] {
        assert!(
            r.contains(&format!("  {name:<7} 1000 scenarios converged")),
            "{r}"
        );
    }
}

#[test]
fn fugue_never_interleaves_two_typing_runs() {
    let r = checks::interleaving();
    assert!(
        r.contains("Fugue  interleaved: forward   0  backward   0"),
        "{r}"
    );
}
