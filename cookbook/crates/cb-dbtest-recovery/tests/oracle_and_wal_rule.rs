//! Shapes 1, 2 and 4: the durable-log oracle, the write-ahead-log invariant, and fail-stop.
use dbtest_recovery::{Driver, oracle, pool_state};
use full_page_writes_pitr::engine::{Db, DbError, Protect};
use full_page_writes_pitr::recover::{RecoverError, recover};

const PAGES: usize = 8;

/// Random work, then a crash that tears one page write at random sectors. Returns the driver, the crashed engine.
fn crash_scenario(mode: Protect, seed: u64) -> (Driver, full_page_writes_pitr::engine::Crashed) {
    let mut d = Driver::new(Db::new(PAGES, mode), seed);
    for round in 0..40 {
        match d.rng.below(10) {
            0..=5 => d.txn(),
            6 => d.open_txn(),
            7 => d.db.checkpoint().unwrap(),
            _ => {
                let from = d.rng.below(PAGES as u64) as usize;
                d.db.background_write(from, 2).unwrap();
            }
        }
        if round > 10 && d.rng.chance(10) {
            break;
        }
    }
    d.txn();
    let mask = d.rng.below(255) as u8;
    d.db.arm_crash(1 + d.rng.below(3), mask);
    for _ in 0..PAGES {
        d.txn();
        if d.db.background_write(d.rng.below(PAGES as u64) as usize, 3) == Err(DbError::Crashed) {
            break;
        }
    }
    let db = std::mem::replace(&mut d.db, Db::new(PAGES, mode));
    (d, db.crash())
}

#[test]
fn recovery_equals_the_durable_log_replayed_from_nothing() {
    let (mut ok, mut fail_stop) = ([0; 3], 0);
    for seed in 0..400 {
        for (m, mode) in [Protect::None, Protect::FullPageWrites, Protect::Doublewrite].into_iter().enumerate() {
            let (d, crashed) = crash_scenario(mode, seed);
            let durable_end = crashed.wal.len() as u64;
            match recover(crashed, mode) {
                Ok(db) => {
                    assert_eq!(pool_state(&db), oracle(PAGES, &d.ops, durable_end), "seed {seed} {mode:?}: recovered state differs from the oracle");
                    assert!(db.damaged_pages().is_empty(), "seed {seed} {mode:?}: recovery returned a database with torn pages");
                    ok[m] += 1;
                }
                // FAIL-STOP: allowed only without protection, and only by saying so
                Err(RecoverError::TornPage { .. }) => {
                    assert_eq!(mode, Protect::None, "seed {seed}: a protected mode failed to repair a torn page");
                    fail_stop += 1;
                }
            }
        }
    }
    println!("recovered: none {} / fpw {} / doublewrite {}; fail-stop without protection: {fail_stop}", ok[0], ok[1], ok[2]);
    assert_eq!(ok[1], 400, "full-page writes must recover every crash");
    assert_eq!(ok[2], 400, "the doublewrite buffer must recover every crash");
    assert!(fail_stop > 0, "no torn page ever hit an unprotected engine: the crash injector is too gentle to prove the protected modes work");
}

#[test]
fn the_wal_rule_no_page_is_ahead_of_the_durable_log() {
    // WAL-before-data: a page on disk may carry a change only if the log record for it is durable. Check the disk after crashes.
    for seed in 0..300 {
        for mode in [Protect::None, Protect::FullPageWrites, Protect::Doublewrite] {
            let (_d, crashed) = crash_scenario(mode, seed);
            let durable_end = crashed.wal.len() as u64;
            for (i, p) in crashed.disk.pages.iter().enumerate() {
                if p.ok() {
                    assert!(p.lsn() as u64 <= durable_end, "seed {seed} {mode:?}: page {i} has LSN {} but the durable log ends at {durable_end}", p.lsn());
                }
            }
            assert!(crashed.disk.control.redo <= durable_end + 1, "seed {seed}: the checkpoint's redo point is beyond the log");
        }
    }
}
