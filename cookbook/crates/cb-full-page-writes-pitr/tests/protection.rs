mod common;
use common::*;
use full_page_writes_pitr::engine::{Db, DbError, Protect};
use full_page_writes_pitr::page::{Op, Page, SECTORS};
use full_page_writes_pitr::recover::{RecoverError, recover};

/// Four pages, a checkpoint, a change to page 0, then a crash that tears the write of page 0 after sectors 0, 1, 2 and 4.
fn scenario(mode: Protect) -> (Driver, Result<Db, RecoverError>) {
    let mut d = Driver::new(Db::new(4, mode));
    let mut r = Rng(5);
    for _ in 0..10 {
        d.txn(&mut r);
    }
    d.db.checkpoint().unwrap();
    let x = d.db.begin();
    d.change(x, 0, 2, Op::Add(100));
    d.change(x, 0, 5, Op::Add(7));
    d.db.commit(x);
    d.db.arm_crash(1, 0b0001_0111);
    assert_eq!(d.db.background_write(0, 1), Err(DbError::Crashed));
    let crashed = std::mem::replace(&mut d.db, Db::new(4, mode)).crash();
    assert!(!crashed.disk.pages[0].ok(), "the torn page fails its checksum");
    let res = recover(crashed, mode);
    (d, res)
}

#[test]
fn without_protection_a_torn_page_stops_recovery() {
    let (_, res) = scenario(Protect::None);
    assert!(matches!(res, Err(RecoverError::TornPage { page: 0, .. })), "{:?}", res.map(|_| ()));
}

#[test]
fn full_page_writes_repair_a_torn_page() {
    let (d, res) = scenario(Protect::FullPageWrites);
    let db = res.expect("recovered");
    assert!(db.damaged_pages().is_empty());
    assert_eq!(pool_state(&db), oracle(4, &d.ops, db.wal.flushed as u64));
}

#[test]
fn the_doublewrite_buffer_repairs_a_torn_page() {
    let (d, res) = scenario(Protect::Doublewrite);
    let db = res.expect("recovered");
    assert!(db.damaged_pages().is_empty());
    assert_eq!(pool_state(&db), oracle(4, &d.ops, db.wal.flushed as u64));
}

#[test]
fn a_checksum_detects_every_possible_tear() {
    let mut r = Rng(3);
    for _ in 0..200 {
        let mut old = Page::zero();
        let mut new = Page::zero();
        for s in 0..7 {
            old.apply(s, Op::Set(r.next()));
            new.apply(s, Op::Set(r.next()));
        }
        old.seal(5);
        new.seal(9);
        assert!(old.ok() && new.ok());
        for mask in 1..255u8 {
            let t = Page::torn(&old, &new, mask);
            assert!(!t.ok(), "mask {mask:08b} gave a page that passes its checksum");
        }
        assert_eq!(Page::torn(&old, &new, 0), old);
        assert_eq!(Page::torn(&old, &new, 255), new);
    }
    assert_eq!(SECTORS, 8);
}

/// One workload, many crashes. After each, recover and compare every page with the oracle built from the durable log.
fn chaos(mode: Protect, seeds: std::ops::RangeInclusive<u64>) -> (u64, u64, u64) {
    let (mut recovered, mut refused, mut silent_damage) = (0, 0, 0);
    for seed in seeds {
        let mut r = Rng(seed * 7919);
        let mut d = Driver::new(Db::new(12, mode));
        'rounds: for _round in 0..6 {
            for _ in 0..25 {
                match r.below(10) {
                    0 => {
                        if d.db.checkpoint().is_err() {
                            break;
                        }
                    }
                    1 | 2 => {
                        let from = r.below(12) as usize;
                        if d.db.background_write(from, 1 + r.below(3) as usize).is_err() {
                            break;
                        }
                    }
                    3 => {
                        if r.below(2) == 0 {
                            d.db.arm_crash(1 + r.below(6), r.below(256) as u8);
                        }
                    }
                    4 => d.open_txn(&mut r), // logged and buffered but not committed: its log record is not flushed yet
                    _ => {
                        d.txn(&mut r);
                    }
                }
            }
            // A crash, whether or not one was armed: the pool is lost and the log keeps what was flushed.
            let crashed = std::mem::replace(&mut d.db, Db::new(12, mode)).crash();
            let durable = crashed.wal.len() as u64;
            d.forget_after(durable);
            match recover(crashed, mode) {
                Ok(db) => {
                    recovered += 1;
                    if !db.damaged_pages().is_empty() {
                        silent_damage += 1;
                        break 'rounds;
                    }
                    assert_eq!(pool_state(&db), oracle(12, &d.ops, durable), "{mode:?} seed {seed}: recovered state differs from the durable log");
                    d.db = db;
                }
                Err(_) => {
                    refused += 1;
                    break 'rounds;
                }
            }
        }
    }
    (recovered, refused, silent_damage)
}

#[test]
fn full_page_writes_survive_random_torn_writes() {
    let (rec, refused, damaged) = chaos(Protect::FullPageWrites, 1..=150);
    assert!(rec > 400, "{rec} recoveries");
    assert_eq!((refused, damaged), (0, 0));
}

#[test]
fn the_doublewrite_buffer_survives_random_torn_writes() {
    let (rec, refused, damaged) = chaos(Protect::Doublewrite, 1..=150);
    assert!(rec > 400, "{rec} recoveries");
    assert_eq!((refused, damaged), (0, 0));
}

#[test]
fn without_protection_random_torn_writes_corrupt_the_database() {
    let (_, refused, damaged) = chaos(Protect::None, 1..=150);
    assert!(refused + damaged > 20, "{refused} refused, {damaged} silently damaged");
}

#[test]
fn recovery_can_itself_be_interrupted() {
    // Crash, recover, crash again at once with nothing flushed in between, recover again: the result is the same.
    let mut r = Rng(11);
    let mut d = Driver::new(Db::new(8, Protect::FullPageWrites));
    for i in 0..60 {
        d.txn(&mut r);
        if i % 20 == 19 {
            d.db.checkpoint().unwrap();
        }
    }
    let crashed = std::mem::replace(&mut d.db, Db::new(8, Protect::FullPageWrites)).crash();
    let durable = crashed.wal.len() as u64;
    let once = recover(crashed.clone_for_test(), Protect::FullPageWrites).unwrap();
    let want = pool_state(&once);
    assert_eq!(want, oracle(8, &d.ops, durable));
    let twice = recover(once.crash(), Protect::FullPageWrites).unwrap();
    assert_eq!(pool_state(&twice), want);
}

trait CloneCrashed {
    fn clone_for_test(&self) -> full_page_writes_pitr::engine::Crashed;
}
impl CloneCrashed for full_page_writes_pitr::engine::Crashed {
    fn clone_for_test(&self) -> full_page_writes_pitr::engine::Crashed {
        full_page_writes_pitr::engine::Crashed { disk: self.disk.clone(), wal: self.wal.clone() }
    }
}

/// The cost side: same workload, three modes.
fn run_load(mode: Protect, ckpt_every: usize) -> full_page_writes_pitr::engine::Stats {
    let mut d = Driver::new(Db::new(200, mode));
    let mut r = Rng(1);
    for i in 0..4000 {
        d.txn(&mut r);
        if i % 7 == 0 {
            d.db.background_write((i * 13) % 200, 1).unwrap();
        }
        if i % ckpt_every == ckpt_every - 1 {
            d.db.checkpoint().unwrap();
        }
    }
    d.db.stats
}

#[test]
fn full_page_writes_cost_log_volume_and_the_doublewrite_costs_page_writes() {
    let none = run_load(Protect::None, 500);
    let fpw = run_load(Protect::FullPageWrites, 500);
    let dw = run_load(Protect::Doublewrite, 500);
    assert_eq!(none.images, 0);
    assert!(fpw.images > 500, "{} images", fpw.images);
    assert!(fpw.wal_bytes > 10 * none.wal_bytes, "{} vs {}", fpw.wal_bytes, none.wal_bytes);
    assert_eq!(dw.wal_bytes, none.wal_bytes, "the doublewrite buffer adds nothing to the log");
    assert_eq!(dw.dw_writes, dw.page_writes, "but every page is written twice");
    assert_eq!(none.dw_writes, 0);
    // a longer checkpoint interval means fewer images: the second and later changes to a page between checkpoints are small
    let rare = run_load(Protect::FullPageWrites, 2000);
    assert!(rare.wal_bytes < fpw.wal_bytes / 2, "{} vs {}", rare.wal_bytes, fpw.wal_bytes);
}
