//! Shape 7: sweep every target. A point-in-time restore to LSN `t` must equal the oracle at `t`, for EVERY `t` the backup allows.
//! One example target proves little; the sweep is cheap and covers every boundary: a target in the middle of a transaction,
//! on a commit, on a checkpoint, on a full-page image.
use dbtest_recovery::{Driver, oracle, pool_state};
use full_page_writes_pitr::engine::{Db, Protect};
use full_page_writes_pitr::pitr::*;

const PAGES: usize = 8;

#[test]
fn restoring_to_every_lsn_equals_the_oracle_at_that_lsn() {
    for mode in [Protect::FullPageWrites, Protect::Doublewrite] {
        let mut d = Driver::new(Db::new(PAGES, mode), 11);
        let mut arch = Archive::new();
        for _ in 0..10 {
            d.txn();
        }
        d.db.checkpoint().unwrap();
        // a clean (non-fuzzy) base backup: every page copied while the database is idle
        let mut b = backup_start(&mut d.db).unwrap();
        for p in 0..PAGES {
            d.db.flush_page(p).unwrap();
            b.copy_page(&d.db, p, None);
        }
        backup_stop(&mut d.db, &mut b);
        for _ in 0..25 {
            d.txn();
            if d.rng.chance(20) {
                d.db.checkpoint().unwrap();
            }
        }
        d.db.wal.flush_all();
        arch.archive(&d.db, true);
        let end = d.db.wal.end();
        let mut restored = 0;
        for target in b.end..=end {
            let db = restore(&b, &mut arch, 1, &Target::Lsn(target), mode).unwrap_or_else(|e| panic!("{mode:?} target {target}: {e:?}"));
            assert_eq!(pool_state(&db), oracle(PAGES, &d.ops, target), "{mode:?}: restore to LSN {target}");
            assert!(db.damaged_pages().is_empty());
            restored += 1;
        }
        // targets before the backup ended would restore an inconsistent database: refused, not guessed
        assert!(matches!(restore(&b, &mut arch, 1, &Target::Lsn(b.end - 1), mode), Err(RestoreError::NotConsistent { .. })));
        assert!(matches!(restore(&b, &mut arch, 1, &Target::Lsn(end + 5), mode), Err(RestoreError::TargetNotReached)));
        assert!(restored > 25);
    }
}
