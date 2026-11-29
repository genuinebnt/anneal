//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all before it
//! prints its report. Each panics with a message that says what went wrong.

use std::io;

use serde_json::json;

use crate::domain::{Account, Command, DomainError, Event, decide, evolve};
use crate::file_store::{Device, FileStore, HEADER, Tail, frame, recover, scan};
use crate::ledger::{CmdError, Ledger, is_conflict};
use crate::projections::ReadModels;
use crate::reactor::Reactor;
use crate::sim::{Sim, check_money, fingerprint, verify};
use crate::store::{EventStore, MemStore, StoreError};
use crate::stored::{NewEvent, SCHEMA, Stored};
use crate::util::{Rng, crc32};

fn opened(l: &mut Ledger<MemStore>, name: &str, amount: i64) {
    l.execute(name, 1, &Command::Open).unwrap();
    if amount > 0 {
        l.execute(name, 2, &Command::Deposit { amount }).unwrap();
    }
}

pub fn check_commands() {
    let mut l = Ledger::new(MemStore::default(), 0); // 0: snapshots off, not a division by zero
    opened(&mut l, "a", 0);
    let stale = l.load("a");
    l.execute("a", 2, &Command::Deposit { amount: 100 })
        .unwrap();
    // the stale state says "no funds", the current one does not: that is a conflict, not a refusal
    let spend = Command::Withdraw {
        amount: 50,
        reason: "r".into(),
    };
    let err = l.try_commit("a", &stale, 3, &spend).unwrap_err();
    assert!(is_conflict(&err), "{err}");
    // the same id for something else is not "already done"
    assert!(matches!(
        l.execute("a", 2, &spend),
        Err(CmdError::Domain(DomainError::IdReused))
    ));
    // a balance that would not fit is refused, not a panic or a negative number
    let huge = Command::Deposit { amount: i64::MAX };
    assert!(matches!(
        l.execute("a", 4, &huge),
        Err(CmdError::Domain(DomainError::Overflow))
    ));
    assert_eq!(l.load("a").balance, 100);
    // facts that `decide` never made still apply without a panic
    let flood = Event::Deposited { amount: i64::MAX };
    assert_eq!(evolve(l.load("a"), &flood).balance, i64::MAX);
    // and reversing such a fact is refused, not a panic
    let mut odd = evolve(Account::default(), &Event::Opened);
    odd = evolve(odd, &Event::Deposited { amount: i64::MIN });
    assert_eq!(
        decide(&odd, &Command::Reverse { target: 2 }),
        Err(DomainError::Overflow)
    );
    // and a store takes nothing that it could not decode later
    let junk = NewEvent {
        payload: json!({"type": "Nonsense"}),
        ..NewEvent::current(9, 0, &Event::Opened)
    };
    let version = l.store.version("a");
    assert!(matches!(
        l.store.append("a", version, vec![junk]),
        Err(StoreError::BadEvent(_))
    ));
}

pub fn check_reactor() {
    let mut l = Ledger::new(MemStore::default(), 8);
    for name in ["a", "b", "c"] {
        opened(&mut l, name, 100);
    }
    // two senders happen to pick the same transfer number
    for (from, amount) in [("a", 10), ("b", 20)] {
        let cmd = Command::TransferOut {
            transfer: 7,
            to: "c".into(),
            amount,
        };
        l.execute(from, 3, &cmd).unwrap();
    }
    // and one sends money to an account that was never opened
    let lost = Command::TransferOut {
        transfer: 8,
        to: "nobody".into(),
        amount: 5,
    };
    l.execute("a", 4, &lost).unwrap();
    let mut reactor = Reactor::default();
    reactor.tick(&mut l, &mut Rng::new(3)).unwrap();
    assert_eq!(l.load("c").balance, 130, "both transfers arrived");
    assert_eq!(l.load("a").balance, 90, "the undeliverable money came back");
    check_money(&l.store, true);
    // the target is opened later, then the reactor loses its checkpoint: the bounced money must not also arrive
    opened(&mut l, "nobody", 0);
    reactor.next_pos = 0;
    reactor.tick(&mut l, &mut Rng::new(4)).unwrap();
    assert_eq!(l.load("nobody").balance, 0);
    check_money(&l.store, true);
}

pub fn check_projection() {
    let mut l = Ledger::new(MemStore::default(), 8);
    opened(&mut l, "a", 100);
    l.now = 90_000;
    l.execute("a", 3, &Command::Reverse { target: 2 }).unwrap();
    let rm = ReadModels::rebuild(&l.store);
    let (first, second) = (rm.daily[&0], rm.daily[&1]);
    assert_eq!((first.deposited, first.reversed), (100, 0));
    assert_eq!((second.deposited, second.reversed), (0, -100));
}

/// A file in memory whose next write can stop half way, or whose next sync can fail.
#[derive(Default)]
struct Flaky {
    bytes: Vec<u8>,
    short_write: bool,
    bad_sync: bool,
}

impl Device for Flaky {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if std::mem::take(&mut self.short_write) {
            self.bytes.extend_from_slice(&bytes[..bytes.len() / 2]);
            return Err(io::Error::other("disk full"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn sync(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.bad_sync) {
            return Err(io::Error::other("sync failed"));
        }
        Ok(())
    }
}

pub fn check_files() {
    let ev = |id: u64| vec![NewEvent::current(id, 0, &Event::Opened)];
    for fail_the_sync in [false, true] {
        let mut store = FileStore::over(MemStore::default(), Flaky::default(), true);
        store.append("a", 0, ev(1)).unwrap();
        store.file.short_write = !fail_the_sync;
        store.file.bad_sync = fail_the_sync;
        assert!(matches!(
            store.append("b", 0, ev(2)),
            Err(StoreError::Io(_))
        ));
        let kept = store.file.bytes.len();
        // the device works again, but writing now would bury the unknown bytes or repeat a position
        assert!(matches!(
            store.append("c", 0, ev(3)),
            Err(StoreError::Poisoned)
        ));
        assert!(matches!(store.sync(), Err(StoreError::Poisoned)));
        assert_eq!(store.file.bytes.len(), kept);
        let (mem, _, _) = recover(&store.file.bytes).expect("a readable log");
        assert_eq!(mem.log.len(), if fail_the_sync { 2 } else { 1 });
    }

    let mut store = FileStore::over(MemStore::default(), Flaky::default(), false);
    store.append("a", 0, ev(1)).unwrap();
    let first = store.file.bytes.len();
    store.append("b", 0, ev(2)).unwrap();
    let good = store.file.bytes.clone();
    // a crash can leave zeros after the data: that is a torn end, not a record
    for zeros in [1, 11, 12, 4096] {
        let mut b = good.clone();
        b.resize(b.len() + zeros, 0);
        let (mem, valid, tail) = recover(&b).expect("zeros are a torn end");
        assert_eq!((mem.log.len(), valid), (2, good.len()));
        assert!(matches!(tail, Tail::Torn { .. }));
    }
    // every cut of the file keeps whole batches only
    for cut in 0..good.len() {
        let (mem, valid, _) = recover(&good[..cut]).expect("a torn end");
        assert_eq!(
            (mem.log.len(), valid),
            if cut < first { (0, 0) } else { (1, first) }
        );
    }
    // any flipped bit in the first frame, its length included, is damage: nothing may be cut off
    for bit in 0..first * 8 {
        let mut b = good.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        assert!(recover(&b).is_err(), "bit {bit}");
    }
    // a zeroed header in front of a good frame is not a torn end: cutting there would lose an acknowledged batch
    let mut b = good.clone();
    b[..HEADER].fill(0);
    assert!(recover(&b).is_err(), "a zeroed header before good data");
    // nor is a bad frame with good data far behind it, past any number of zeros
    let mut b = good[..first].to_vec();
    b[first - 1] ^= 1;
    b.resize(first + 4096, 0);
    b.extend_from_slice(&good[first..]);
    assert!(recover(&b).is_err(), "data far behind a bad frame");
    // a frame whose checksums are right but whose content is wrong is refused when opening, not met later
    let mut batch: Vec<Stored> = serde_json::from_slice(scan(&good).0[0]).unwrap();
    assert!(
        recover(&[good.clone(), frame(&serde_json::to_vec(&batch).unwrap())].concat()).is_err(),
        "a repeated position"
    );
    batch[0].schema = SCHEMA + 1;
    assert!(
        recover(&frame(&serde_json::to_vec(&batch).unwrap())).is_err(),
        "a newer schema"
    );
}

/// The CRC-32 the file store frames with gives the standard check value.
pub fn check_crc32() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

/// One big run on the memory store with a report, read-side time travel, determinism, and 25 more seeded runs with
/// every invariant checked each time.
pub fn seeded_runs() {
    // one big run on the memory store, with a report
    let mut sim = Sim::new(MemStore::default(), 42, 4, 6);
    sim.run(6000);
    sim.quiesce();
    verify(&mut sim);
    println!(
        "stats: {:?}, reactor sent {} absorbed {} duplicates",
        sim.stats, sim.reactor.sent, sim.reactor.absorbed
    );
    println!(
        "outbox: {} events, consumer received {} deliveries, applied {} (deduped)",
        sim.outbox.marked,
        sim.consumer.received,
        sim.consumer.applied.len()
    );
    assert!(
        sim.stats.conflicts > 0,
        "interleaved writers must produce real conflicts"
    );
    assert!(sim.stats.rejected > 0 && sim.stats.applied > 100);
    assert!(
        sim.reactor.absorbed > 0,
        "idempotent commands absorbed duplicate deliveries"
    );
    assert!(sim.ledger.snapshot_hits > 0, "snapshots were used");
    println!("top spenders: {:?}", sim.rm.top_spenders(3));
    let day_rows: Vec<_> = sim.rm.daily.iter().take(2).collect();
    println!("daily totals (first days): {day_rows:?}");
    assert_eq!(sim.rm.top_spenders(3).len(), 3);

    // read-side time travel: the model at an earlier global position equals a replay up to there
    let mid = sim.ledger.store.read_all(0).len() as u64 / 2;
    let past = ReadModels::as_of(&sim.ledger.store, mid);
    assert_eq!(past.next_pos, mid);
    assert_ne!(past, sim.rm);
    let mut manual = ReadModels::default();
    for s in &sim.ledger.store.read_all(0)[..mid as usize] {
        manual.apply(s);
    }
    manual.next_pos = mid;
    assert_eq!(past, manual);

    // determinism: same seed, same log; different seed, different log
    let fp = fingerprint(sim.ledger.store.read_all(0));
    let mut again = Sim::new(MemStore::default(), 42, 4, 6);
    again.run(6000);
    again.quiesce();
    assert_eq!(
        fp,
        fingerprint(again.ledger.store.read_all(0)),
        "replay is deterministic"
    );
    let mut other = Sim::new(MemStore::default(), 43, 4, 6);
    other.run(6000);
    other.quiesce();
    assert_ne!(fp, fingerprint(other.ledger.store.read_all(0)));

    // many seeds, varying writer counts, all invariants each time
    for seed in 1..=25u64 {
        let mut s = Sim::new(
            MemStore::default(),
            seed,
            2 + (seed % 5) as usize,
            3 + seed % 6,
        );
        s.run(1500);
        s.quiesce();
        verify(&mut s);
    }
    println!("25 more seeded runs: all invariants hold");
}
