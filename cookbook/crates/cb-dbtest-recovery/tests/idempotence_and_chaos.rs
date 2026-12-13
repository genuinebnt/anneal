//! Shapes 3 and 5: idempotence of redo, a crash at every prefix of recovery, and a kill-and-recover chaos loop.
use dbtest_recovery::{Driver, oracle, pool_state};
use full_page_writes_pitr::engine::{Db, DbError, Protect};
use full_page_writes_pitr::page::Page;
use full_page_writes_pitr::recover::{recover, replay};

const PAGES: usize = 8;

fn workload(seed: u64, mode: Protect) -> Driver {
    let mut d = Driver::new(Db::new(PAGES, mode), seed);
    for _ in 0..60 {
        match d.rng.below(8) {
            0..=4 => d.txn(),
            5 => d.db.checkpoint().unwrap(),
            _ => {
                let from = d.rng.below(PAGES as u64) as usize;
                d.db.background_write(from, 2).unwrap();
            }
        }
    }
    d.txn();
    d
}

#[test]
fn redo_is_idempotent_and_a_crash_at_every_prefix_of_recovery_is_harmless() {
    // All three modes. With full-page writes every page's first change after a checkpoint is a whole image, which resets the page and
    // hides a missing LSN test; with plain deltas (Protect::None) only the page-LSN comparison makes redo safe to repeat.
    for (seed, mode) in (0..40).flat_map(|s| [Protect::None, Protect::FullPageWrites, Protect::Doublewrite].map(|m| (s, m))) {
        let d = workload(seed, mode);
        let (log, ctl) = (d.db.wal.durable(), d.db.disk.control);
        let start: Vec<Page> = d.db.disk.pages.clone();
        // the reference: one complete redo
        let (mut once, mut dirty) = (start.clone(), vec![false; PAGES]);
        replay(&mut once, &mut dirty, &log, ctl.redo, u64::MAX).unwrap();
        // idempotent: redo the result again, nothing changes
        let mut twice = once.clone();
        replay(&mut twice, &mut vec![false; PAGES], &log, ctl.redo, u64::MAX).unwrap();
        assert_eq!(once, twice, "seed {seed} {mode:?}: redo twice differs from redo once");
        // crash at EVERY point of recovery: apply the first `cut` records, "crash", start over from the same disk plus
        // whatever pages recovery had already written, then finish. Same end state, every time.
        for cut in 0..=log.len() as u64 {
            let mut pool = start.clone();
            replay(&mut pool, &mut vec![false; PAGES], &log, ctl.redo, cut).unwrap();
            replay(&mut pool, &mut vec![false; PAGES], &log, ctl.redo, u64::MAX).unwrap();
            assert_eq!(pool, once, "seed {seed} {mode:?}: crash after record {cut} of recovery changed the outcome");
        }
        assert_eq!(once.iter().map(|p| std::array::from_fn::<u64, 7, _>(|i| p.slot(i))).collect::<Vec<_>>(), oracle(PAGES, &d.ops, log.len() as u64));
    }
}

#[test]
fn recovering_twice_with_no_work_between_is_a_no_op() {
    for seed in 0..60 {
        let mut d = workload(seed, Protect::FullPageWrites);
        d.db.arm_crash(1, 0b0000_0110);
        let _ = d.db.background_write(0, 3);
        let first = recover(std::mem::replace(&mut d.db, Db::new(PAGES, Protect::FullPageWrites)).crash(), Protect::FullPageWrites).unwrap();
        let s1 = pool_state(&first);
        let second = recover(first.crash(), Protect::FullPageWrites).unwrap();
        assert_eq!(s1, pool_state(&second), "seed {seed}: a second crash right after recovery changed the data");
    }
}

#[test]
fn the_chaos_loop_crash_recover_work_repeat() {
    // The shape of RocksDB's crash test and of Jepsen's kill nemesis: 30 rounds of work, an injected crash with a torn page,
    // recovery, and a comparison with the oracle, on the SAME database, so damage left by one round would show in the next.
    for seed in 0..25 {
        for mode in [Protect::FullPageWrites, Protect::Doublewrite] {
            let mut d = Driver::new(Db::new(PAGES, mode), seed);
            for round in 0..30 {
                for _ in 0..d.rng.below(6) {
                    if d.rng.chance(15) {
                        d.open_txn();
                    } else {
                        d.txn();
                    }
                }
                if d.rng.chance(30) {
                    d.db.checkpoint().unwrap();
                }
                let mask = d.rng.below(256) as u8;
                d.db.arm_crash(1 + d.rng.below(2), mask);
                for _ in 0..4 {
                    d.txn();
                    let p = d.rng.below(PAGES as u64) as usize;
                    if d.db.background_write(p, 4) == Err(DbError::Crashed) {
                        break;
                    }
                }
                let crashed = std::mem::replace(&mut d.db, Db::new(PAGES, mode)).crash();
                let durable_end = crashed.wal.len() as u64;
                d.forget_after(durable_end); // their LSNs will be reused after recovery
                d.db = recover(crashed, mode).unwrap_or_else(|e| panic!("seed {seed} {mode:?} round {round}: {e:?}"));
                assert_eq!(pool_state(&d.db), oracle(PAGES, &d.ops, durable_end), "seed {seed} {mode:?} round {round}");
                assert!(d.db.damaged_pages().is_empty());
            }
        }
    }
}
