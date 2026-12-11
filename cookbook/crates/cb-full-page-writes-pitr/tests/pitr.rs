mod common;
use common::*;
use full_page_writes_pitr::engine::{Db, Protect};
use full_page_writes_pitr::page::Op;
use full_page_writes_pitr::pitr::*;
use full_page_writes_pitr::recover::RecoverError;

const PAGES: usize = 16;

struct World {
    d: Driver,
    arch: Archive,
    commits: Vec<(u32, u64)>, // (xid, commit lsn)
    r: Rng,
}

impl World {
    fn new(mode: Protect) -> World {
        World { d: Driver::new(Db::new(PAGES, mode)), arch: Archive::new(), commits: vec![], r: Rng(77) }
    }
    fn txns(&mut self, n: usize) {
        for _ in 0..n {
            let c = self.d.txn(&mut self.r);
            self.commits.push(c);
        }
    }
    /// A fuzzy base backup: pages are copied one by one while the database keeps running, and some copies catch a page mid-write.
    fn fuzzy_backup(&mut self) -> Backup {
        self.d.db.checkpoint().unwrap();
        let mut b = backup_start(&mut self.d.db).unwrap();
        for p in 0..PAGES {
            self.txns(2);
            // make sure page p is changed after the checkpoint, so it is dirty when it is copied
            let x = self.d.db.begin();
            self.d.change(x, p, 0, Op::Add(1));
            self.commits.push((x, self.d.db.commit(x)));
            if p % 4 == 1 {
                b.copy_page(&self.d.db, p, Some(0b0110_1101));
            } else {
                self.d.db.background_write(p, 3).unwrap();
                b.copy_page(&self.d.db, p, None);
            }
        }
        backup_stop(&mut self.d.db, &mut b);
        b
    }
    fn archive_all(&mut self) {
        self.d.db.wal.flush_all();
        self.arch.archive(&self.d.db, true);
    }
}

#[test]
fn a_fuzzy_backup_restores_to_the_latest_state() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(30);
    let b = w.fuzzy_backup();
    w.txns(25);
    w.archive_all();
    let end = w.d.db.wal.end();
    assert!(b.pages.iter().any(|p| !p.ok()), "the backup contains torn pages: it is not usable by itself");
    let db = restore(&b, &mut w.arch, 1, &Target::Latest, Protect::FullPageWrites).unwrap();
    assert!(db.damaged_pages().is_empty());
    assert_eq!(pool_state(&db), oracle(PAGES, &w.d.ops, end));
    assert_eq!(db.tli, 2, "promotion starts a new timeline");
}

#[test]
fn a_fuzzy_backup_without_full_page_writes_is_not_restorable() {
    let mut w = World::new(Protect::None);
    w.txns(30);
    let b = w.fuzzy_backup();
    w.txns(25);
    w.archive_all();
    let res = restore(&b, &mut w.arch, 1, &Target::Latest, Protect::None);
    assert!(matches!(res, Err(RestoreError::Redo(RecoverError::TornPage { .. }))), "{:?}", res.map(|_| ()));
}

#[test]
fn restoring_to_a_target() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(10);
    let b = w.fuzzy_backup();
    w.txns(5);
    let before_batch = w.d.db.restore_point("before_batch");
    w.txns(4);
    let (bad_xid, _) = {
        let xid = w.d.db.begin();
        w.d.change(xid, 3, 1, Op::Set(0)); // the mistake: a statement that wipes a slot
        w.d.change(xid, 4, 1, Op::Set(0));
        let c = (xid, w.d.db.commit(xid));
        w.commits.push(c);
        c
    };
    w.txns(6);
    w.archive_all();
    let st = |db: &Db| pool_state(db);
    let restore_to = |w: &mut World, t: Target| restore(&b, &mut w.arch, 1, &t, Protect::FullPageWrites).unwrap();

    // a named restore point
    let db = restore_to(&mut w, Target::Name("before_batch".into()));
    assert_eq!(st(&db), oracle(PAGES, &w.d.ops, before_batch));

    // just before the bad transaction, and just after it
    let first = w.d.ops.iter().find(|o| o.xid == bad_xid).unwrap().lsn;
    let db = restore_to(&mut w, Target::Xid { xid: bad_xid, inclusive: false });
    assert_eq!(st(&db), oracle(PAGES, &w.d.ops, first - 1));
    assert_ne!(st(&db), oracle(PAGES, &w.d.ops, w.d.db.wal.end()), "the mistake is not in the restored state");
    let commit = w.commits.iter().find(|c| c.0 == bad_xid).unwrap().1;
    let db = restore_to(&mut w, Target::Xid { xid: bad_xid, inclusive: true });
    assert_eq!(st(&db), oracle(PAGES, &w.d.ops, commit));

    // the last transaction that committed at or before a time (commit times are 1, 2, 3, ...)
    let first_after = w.commits.iter().position(|c| c.1 > b.end).unwrap();
    let t = first_after as u64 + 3; // the third commit after the backup ended
    let db = restore_to(&mut w, Target::Time(t));
    assert_eq!(st(&db), oracle(PAGES, &w.d.ops, w.commits[t as usize - 1].1));
    // a time inside the backup window is refused: the pages would be inconsistent
    assert!(matches!(restore(&b, &mut w.arch, 1, &Target::Time(12), Protect::FullPageWrites), Err(RestoreError::NotConsistent { .. })));

    // an arbitrary LSN after the backup ended, and one that does not exist
    let x = b.end + 7;
    let db = restore_to(&mut w, Target::Lsn(x));
    assert_eq!(st(&db), oracle(PAGES, &w.d.ops, x));
    assert_eq!(restore(&b, &mut w.arch, 1, &Target::Lsn(1_000_000), Protect::FullPageWrites).err(), Some(RestoreError::TargetNotReached));
    assert_eq!(restore(&b, &mut w.arch, 1, &Target::Name("nope".into()), Protect::FullPageWrites).err(), Some(RestoreError::TargetNotReached));
}

#[test]
fn a_restore_may_not_stop_before_the_backup_ended() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(10);
    let b = w.fuzzy_backup();
    w.txns(5);
    w.archive_all();
    let res = restore(&b, &mut w.arch, 1, &Target::Lsn(b.redo + 1), Protect::FullPageWrites);
    assert!(matches!(res, Err(RestoreError::NotConsistent { .. })), "{:?}", res.map(|_| ()));
}

#[test]
fn the_archive_lags_the_log_by_whole_segments() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(5);
    let b = w.fuzzy_backup();
    w.txns(37);
    w.d.db.wal.flush_all();
    let end = w.d.db.wal.end();
    w.arch.archive(&w.d.db, false);
    let archived = w.arch.end(1);
    assert_eq!(archived, end / SEGMENT * SEGMENT);
    assert!(archived < end, "the last {} records are not archived yet", end - archived);
    let db = restore(&b, &mut w.arch, 1, &Target::Latest, Protect::FullPageWrites).unwrap();
    assert_eq!(pool_state(&db), oracle(PAGES, &w.d.ops, archived), "a disaster now loses the unarchived tail");
    w.arch.archive(&w.d.db, true);
    assert_eq!(w.arch.end(1), end, "a forced segment switch archives the rest");
}

#[test]
fn a_gap_in_the_archive_stops_the_restore() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(5);
    let b = w.fuzzy_backup();
    w.txns(30);
    w.archive_all();
    let t = w.arch.tl.get_mut(&1).unwrap();
    t.recs.drain(60..76); // one segment lost
    let res = restore(&b, &mut w.arch, 1, &Target::Latest, Protect::FullPageWrites);
    assert_eq!(res.err(), Some(RestoreError::TargetNotReached));
}

#[test]
fn timelines_keep_the_abandoned_future_and_the_new_one_apart() {
    let mut w = World::new(Protect::FullPageWrites);
    w.txns(10);
    let b = w.fuzzy_backup();
    w.txns(8);
    let fork = w.d.db.restore_point("fork");
    w.txns(12); // the future that will be abandoned
    w.archive_all();
    let ops1 = w.d.ops.clone();
    let end1 = w.d.db.wal.end();

    // Restore to the fork and carry on from there: timeline 2.
    let db2 = restore(&b, &mut w.arch, 1, &Target::Name("fork".into()), Protect::FullPageWrites).unwrap();
    assert_eq!((db2.tli, w.arch.tl[&2].parent), (2, Some((1, fork))));
    let mut d2 = Driver::new(db2);
    d2.ops = ops1.iter().copied().filter(|o| o.lsn <= fork).collect();
    let mut r = Rng(1234);
    for _ in 0..9 {
        d2.txn(&mut r);
    }
    d2.db.wal.flush_all();
    w.arch.archive(&d2.db, true);
    let end2 = d2.db.wal.end();
    assert_ne!(pool_state(&d2.db), oracle(PAGES, &ops1, end1), "the two futures differ");

    // The log along timeline 2 is the old one up to the fork, then the new one, with no repeated or missing LSN.
    let path = w.arch.path(2, u64::MAX);
    assert!(path.iter().enumerate().all(|(i, r)| r.lsn() == i as u64 + 1));
    assert_eq!(path.len() as u64, end2);

    // Restoring timeline 2 gives the new future; restoring timeline 1 still gives the old one.
    let db = restore(&b, &mut w.arch, 2, &Target::Latest, Protect::FullPageWrites).unwrap();
    assert_eq!(pool_state(&db), pool_state(&d2.db));
    assert_eq!(db.tli, 3);
    let db = restore(&b, &mut w.arch, 1, &Target::Latest, Protect::FullPageWrites).unwrap();
    assert_eq!(pool_state(&db), oracle(PAGES, &ops1, end1));
}
