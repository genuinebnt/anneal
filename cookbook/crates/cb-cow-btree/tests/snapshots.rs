use cow_btree::tree::*;

#[test]
fn a_reader_keeps_its_version_while_the_writer_commits_and_commits() {
    let mut db = Db::create();
    db.write(|t| (0..200).for_each(|k| t.put(k, 1)));
    let old = db.begin_read();
    for round in 2..=40u64 {
        db.write(|t| (0..200).for_each(|k| t.put(k, round)));
        db.check().unwrap();
        // the old reader still sees every key at version 1: none of its pages was recycled under it
        assert_eq!(old.get(&db, 77), Some(1));
        assert!(old.range(&db, 0, 200).iter().all(|e| e.1 == 1) && old.range(&db, 0, 200).len() == 200);
    }
    assert_eq!(db.get(77), Some(40));
    assert_eq!(old.txid, 1);
}

#[test]
fn pages_are_reused_once_the_last_old_reader_is_gone() {
    let run = |hold: bool| {
        let mut db = Db::create();
        db.write(|t| (0..200).for_each(|k| t.put(k, 1)));
        let reader = if hold { Some(db.begin_read()) } else { None };
        for round in 2..=60u64 {
            db.write(|t| (0..200).for_each(|k| t.put(k, round)));
        }
        let pages_while_held = db.stats().file_pages;
        drop(reader);
        for round in 61..=120u64 {
            db.write(|t| (0..200).for_each(|k| t.put(k, round)));
        }
        db.check().unwrap();
        (pages_while_held, db.stats().file_pages)
    };
    let (held, held_after) = run(true);
    let (free_run, free_after) = run(false);
    // An old reader pins one whole version per commit it outlives, so the file grows while it is held...
    assert!(held > free_run * 3, "held {held}, never held {free_run}");
    // ...and stops growing the moment it is dropped (the freelist is consumed, not extended).
    assert!(held_after < held + held / 2, "after drop: {held} -> {held_after}");
    assert!(free_after <= free_run + 4, "without a reader the file stays flat: {free_run} -> {free_after}");
}

#[test]
fn reopening_the_file_gives_the_last_commit_and_its_freelist() {
    let mut db = Db::create();
    for round in 1..=10u64 {
        db.write(|t| (0..100).for_each(|k| t.put(k, round)));
    }
    let file = db.disk.crash_at(db.disk.trace.len(), 0, 0);
    let db2 = Db::open(file).unwrap();
    assert_eq!(db2.txid, 10);
    assert_eq!(db2.get(50), Some(10));
    db2.check().unwrap();
    assert_eq!(db2.stats().free_pages, db.stats().free_pages);
}
