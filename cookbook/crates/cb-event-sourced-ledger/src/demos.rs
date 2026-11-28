//! The demos the binary prints: the basics (idempotency, rules, undo, time travel, snapshots), upcasting,
//! optimistic concurrency, and crash recovery on the file store. Each one asserts what it shows.

use std::{fs, io};

use serde_json::{Value, json};

use crate::domain::{Account, CmdId, Command, DomainError, Event};
use crate::file_store::{FileStore, Tail};
use crate::ledger::{CmdError, Ledger, Outcome};
use crate::projections::ReadModels;
use crate::sim::{Sim, fingerprint, verify};
use crate::store::{EventStore, MemStore, StoreError};
use crate::stored::{NewEvent, decode, fold};

pub fn demo_basics() {
    let mut l = Ledger::new(MemStore::default(), 4);
    let a = "acct-demo";
    l.execute(a, 1, &Command::Open).unwrap();
    l.execute(a, 2, &Command::Deposit { amount: 100 }).unwrap();
    // idempotency: the very same command id again changes nothing
    assert_eq!(
        l.execute(a, 2, &Command::Deposit { amount: 100 }).unwrap(),
        Outcome::Duplicate
    );
    assert_eq!(l.load(a).balance, 100);
    // domain rules live in decide
    let err = l
        .execute(
            a,
            3,
            &Command::Withdraw {
                amount: 500,
                reason: "x".into(),
            },
        )
        .unwrap_err();
    assert!(matches!(
        err,
        CmdError::Domain(DomainError::Insufficient {
            have: 100,
            need: 500
        })
    ));
    println!("decide rejected an overdraft: {err}");

    // UNDO via compensation: history grows, nothing is deleted
    l.execute(
        a,
        4,
        &Command::Withdraw {
            amount: 30,
            reason: "mistake".into(),
        },
    )
    .unwrap(); // version 3
    assert_eq!(l.load(a).balance, 70);
    l.execute(a, 5, &Command::Reverse { target: 3 }).unwrap(); // version 4
    assert_eq!(l.load(a).balance, 100);
    assert_eq!(
        l.store.version(a),
        4,
        "the mistake AND its correction are both in the log"
    );
    assert!(matches!(
        l.execute(a, 6, &Command::Reverse { target: 3 }),
        Err(CmdError::Domain(DomainError::AlreadyReversed(3)))
    ));
    assert!(matches!(
        l.execute(a, 7, &Command::Reverse { target: 1 }),
        Err(CmdError::Domain(DomainError::NotReversible(1)))
    ));

    // TIME TRAVEL: state as of each version
    let balances: Vec<i64> = (1..=4).map(|v| l.state_at(a, v).balance).collect();
    println!("balance as of v1..v4: {balances:?}");
    assert_eq!(balances, vec![0, 100, 70, 100]);
    assert_eq!(l.state_at(a, 4), l.load_full(a));

    // SNAPSHOTS every 4 events (crossed at version 4): the next load starts from it
    assert_eq!(l.snaps.get(a).map(|s| s.version), Some(4));
    l.execute(a, 8, &Command::Deposit { amount: 1 }).unwrap();
    assert_eq!(l.load(a), l.load_full(a));
    assert!(l.snapshot_hits >= 1);
}

pub fn demo_upcasting() {
    let mut store = MemStore::default();
    // history written by the OLD code (schema 1): different field names, no `reason`
    let old = |payload: Value| NewEvent {
        cmd: CmdId::Client(0),
        print: 0,
        ts: 0,
        schema: 1,
        payload,
    };
    store
        .append("acct-old", 0, vec![old(json!({"type": "Opened"}))])
        .unwrap();
    store
        .append(
            "acct-old",
            1,
            vec![old(json!({"type": "Deposited", "data": {"cents": 1000}}))],
        )
        .unwrap();
    store
        .append(
            "acct-old",
            2,
            vec![old(json!({"type": "Withdrawn", "data": {"amt": 250}}))],
        )
        .unwrap();
    // the NEW code appends schema 2 to the same stream
    let new = NewEvent::current(
        9,
        0,
        &Event::Withdrawn {
            amount: 50,
            reason: "atm".into(),
        },
    );
    store.append("acct-old", 3, vec![new]).unwrap();

    let log = store.read_stream("acct-old", 0);
    assert_eq!(
        decode(&log[2]),
        Event::Withdrawn {
            amount: 250,
            reason: "legacy".into()
        }
    );
    assert_eq!(log[2].schema, 1, "stored bytes keep their original schema");
    assert_eq!(
        log[2].payload["data"]["amt"], 250,
        "history is never rewritten"
    );
    let acc = log.iter().fold(Account::default(), fold);
    assert_eq!(acc.balance, 700);
    println!(
        "upcast v1 -> v2 on read: v1 {} became {:?}",
        log[2].payload,
        decode(&log[2])
    );
}

pub fn demo_optimistic_concurrency() {
    let mut store = MemStore::default();
    let ev = || vec![NewEvent::current(1, 0, &Event::Opened)];
    store.append("s", 0, ev()).unwrap();
    let err = store.append("s", 0, ev()).unwrap_err(); // second writer used a stale expected version
    assert!(matches!(
        err,
        StoreError::Conflict {
            expected: 0,
            actual: 1,
            ..
        }
    ));
    println!("stale writer rejected: {err}");
}

pub fn demo_crash_recovery(seed: u64) -> io::Result<()> {
    // a directory of this run's own: two runs at once must not share a file
    let dir = std::env::temp_dir().join(format!("cookbook_ledger_{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let path = dir.join("ledger.log");
    let _ = fs::remove_file(&path);

    let (store, tail) = FileStore::open(&path, false)?;
    assert_eq!(tail, Tail::Clean);
    let mut sim = Sim::new(store, seed, 4, 6);
    sim.run(1500);
    sim.quiesce();
    verify(&mut sim);
    sim.ledger.store.sync().expect("sync"); // group commit: one fsync for the whole run
    let original = sim.ledger.store.read_all(0).to_vec();

    // the same seed on the in-memory store produces the byte-identical log (store is a pure detail)
    let mut twin = Sim::new(MemStore::default(), seed, 4, 6);
    twin.run(1500);
    twin.quiesce();
    assert_eq!(
        fingerprint(&original),
        fingerprint(twin.ledger.store.read_all(0)),
        "file store == memory store"
    );
    drop(sim);

    // clean reopen: everything is back
    let (reopened, tail) = FileStore::open(&path, false)?;
    assert_eq!(
        (tail, reopened.read_all(0).len()),
        (Tail::Clean, original.len())
    );
    drop(reopened);

    // CRASH: chop the last 5 bytes, as if power failed mid-write of the last batch
    let bytes = fs::read(&path)?;
    fs::write(&path, &bytes[..bytes.len() - 5])?;
    let (recovered, tail) = FileStore::open(&path, true)?;
    let kept = recovered.read_all(0).len();
    println!(
        "crash: {} of {} events survive, tail was {tail:?}",
        kept,
        original.len()
    );
    assert!(matches!(tail, Tail::Torn { .. }));
    assert!(
        kept < original.len() && kept + 2 >= original.len(),
        "only the last batch is lost"
    );
    assert_eq!(
        recovered.read_all(0),
        &original[..kept],
        "the survivors are an exact prefix"
    );

    // reproject from scratch and cross-check with the aggregates; versions are still gapless
    let mut ledger = Ledger::new(recovered, 8);
    let rm = ReadModels::rebuild(&ledger.store);
    for stream in ledger.store.streams() {
        let evs = ledger.store.read_stream(&stream, 0);
        assert!(
            evs.iter()
                .enumerate()
                .all(|(i, s)| s.version == i as u64 + 1)
        );
        assert_eq!(rm.balances[&stream], ledger.load_full(&stream).balance);
    }
    // the system keeps working after recovery, and a second reopen sees the new events too
    ledger
        .execute("acct-0", 7_000_001, &Command::Deposit { amount: 5 })
        .unwrap();
    let total = ledger.store.read_all(0).len();
    drop(ledger);
    let (again, tail) = FileStore::open(&path, true)?;
    assert_eq!((tail, again.read_all(0).len()), (Tail::Clean, total));

    // bit rot in the middle: open refuses, and every byte stays where it was for someone to repair
    let mut bytes = fs::read(&path)?;
    bytes[20] ^= 0x40;
    fs::write(&path, &bytes)?;
    let refused = FileStore::open(&path, true).err().expect("damage");
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&path)?, bytes, "nothing was cut off");
    println!("bit flip in the first frame: {refused}");
    fs::remove_dir_all(&dir)?;
    Ok(())
}
