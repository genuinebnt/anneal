//! Part 1's checks: the logical-logging hazards, the fuzzy checkpoint's redo start, log volume per scheme, and the
//! crash test (every scheme x checkpoint policy, crashed at random events, must recover exactly the durable commits).

use std::collections::BTreeMap;
use std::time::Instant;

use crate::db::{Db, Disk, Image, Rng, TxSpec, redo_points};
use crate::records::{Ck, NPAGES, Op, Page, Rec, SLOTS, Scheme, blank_pages};
use crate::recovery::{recover, replay_cmd};

fn gen_workload(rng: &mut Rng, n_tx: usize) -> Vec<TxSpec> {
    (0..n_tx)
        .map(|_| {
            let ops = (0..1 + rng.below(4))
                .map(|_| {
                    let key = rng.below(NPAGES) * SLOTS + rng.below(8); // few hot slots per page: updates overlap
                    match rng.below(10) {
                        0..=4 => Op::Add(key, rng.below(100) as i64 - 50),
                        5..=7 => Op::Set(key, rng.below(1000) as i64),
                        _ => Op::SetSeq(key),
                    }
                })
                .collect();
            TxSpec {
                ops,
                abort: rng.below(100) < 15,
            }
        })
        .collect()
}

/// Expected state: the effects of exactly the transactions whose commit record is durable.
fn expected(db: &Db, flushed: u64) -> (Vec<i64>, usize) {
    let mut state = vec![0i64; NPAGES * SLOTS];
    let mut n = 0;
    for (effects, lsn) in &db.commits {
        if *lsn <= flushed {
            n += 1;
            effects.iter().for_each(|&(k, v)| state[k] = v);
        }
    }
    (state, n)
}

fn flatten(pages: &[Page]) -> Vec<i64> {
    pages.iter().flat_map(|p| p.v.iter().copied()).collect()
}

pub fn crash_tests() {
    println!(
        "-- crash tests: 150 workloads x 12 random crash points per (scheme, checkpoint policy); recovered state == durable commits"
    );
    let configs: Vec<(Scheme, Ck)> = vec![
        (Scheme::Physical, Ck::None),
        (Scheme::Physical, Ck::Blocking),
        (Scheme::Physical, Ck::Fuzzy),
        (Scheme::Physiological, Ck::None),
        (Scheme::Physiological, Ck::Blocking),
        (Scheme::Physiological, Ck::Sharp),
        (Scheme::Physiological, Ck::Fuzzy),
        (Scheme::Logical, Ck::None),
        (Scheme::Logical, Ck::Sharp),
    ];
    println!(
        "   {:<14}{:<10}{:>6}{:>12}{:>12}{:>12}{:>14}{:>14}",
        "scheme", "ckpt", "runs", "redo scan", "redone", "undone", "retained B", "ckpt flushes"
    );
    let mut retained: HashMap2 = HashMap2::new();
    for (scheme, ck) in configs {
        let mut rng = Rng::new(0x5eed_0000 + scheme as u64 * 77 + ck as u64 * 13);
        let (mut runs, mut scan, mut redone, mut undone, mut kept, mut flushes) =
            (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        for w in 0..150u64 {
            let wl = gen_workload(&mut rng, 30);
            let seed = rng.next();
            let mut full = Db::new(scheme, ck, seed, None, true);
            assert!(full.run(&wl).is_ok());
            let total = full.ev;
            for _ in 0..12 {
                let crash_at = 1 + rng.below(total + 1).min(total.saturating_sub(1));
                let mut db = Db::new(scheme, ck, seed, Some(crash_at), true);
                let _ = db.run(&wl); // Err(Crash) at the chosen event (or completes if the crash point is the very end)
                let img = db.image();
                let (pages, st) = recover(&img, scheme, true);
                let (exp, _) = expected(&db, db.flushed);
                assert_eq!(
                    flatten(&pages),
                    exp,
                    "{scheme:?}/{ck:?} workload {w} crash at event {crash_at}/{total}"
                );
                runs += 1;
                scan += st.scanned;
                redone += st.redone;
                undone += st.undone;
                kept += img.log.iter().map(|r| r.bytes() as u64).sum::<u64>();
                flushes += db.ckpt_pages_flushed;
            }
        }
        retained.insert((scheme, ck), kept / runs);
        println!(
            "   {:<14}{:<10}{runs:>6}{:>12.1}{:>12.1}{:>12.2}{:>14}{:>14.1}",
            format!("{scheme:?}"),
            format!("{ck:?}"),
            scan as f64 / runs as f64,
            redone as f64 / runs as f64,
            undone as f64 / runs as f64,
            kept / runs,
            flushes as f64 / runs as f64
        );
    }
    // truncation really shrinks the retained log
    for scheme in [Scheme::Physical, Scheme::Physiological] {
        assert!(
            retained[&(scheme, Ck::Fuzzy)] < retained[&(scheme, Ck::None)],
            "{scheme:?}: fuzzy checkpoints truncate the log"
        );
        assert!(retained[&(scheme, Ck::Blocking)] < retained[&(scheme, Ck::None)]);
    }
    assert!(retained[&(Scheme::Logical, Ck::Sharp)] < retained[&(Scheme::Logical, Ck::None)]);
    println!(
        "   (fuzzy flushes 0 pages at the checkpoint and keeps a longer log than blocking: its redo start is min recLSN, not the checkpoint)"
    );
}

type HashMap2 = std::collections::HashMap<(Scheme, Ck), u64>;

pub fn size_and_time() {
    println!(
        "-- same workload (600 txns, 4 small updates each) under each scheme: log volume and full-log recovery"
    );
    let mut rng = Rng::new(0xabcdef);
    let wl: Vec<TxSpec> = (0..600)
        .map(|_| TxSpec {
            ops: (0..4)
                .map(|_| Op::Add(rng.below(NPAGES * SLOTS), 1 + rng.below(9) as i64))
                .collect(),
            abort: false,
        })
        .collect();
    println!(
        "   {:<14}{:>12}{:>14}{:>12}{:>14}{:>12}",
        "scheme", "log MB", "bytes/update", "redo ops", "recover us", "bytes/txn"
    );
    let mut per_update = BTreeMap::new();
    for scheme in [Scheme::Logical, Scheme::Physiological, Scheme::Physical] {
        let mut db = Db::new(scheme, Ck::None, 1, None, false);
        db.run(&wl).ok().unwrap();
        let img = Image {
            disk: Disk {
                pages: blank_pages(),
                master: None,
            },
            log: db.log.iter().cloned().collect(),
        };
        let t = Instant::now();
        let (pages, st) = recover(&img, scheme, true);
        let el = t.elapsed();
        assert_eq!(
            flatten(&pages),
            flatten(&db.mem),
            "{scheme:?}: full replay reproduces the live state"
        );
        let bpu = db.bytes_appended as f64 / db.updates as f64;
        per_update.insert(scheme as u8, bpu);
        println!(
            "   {:<14}{:>12.2}{bpu:>14.1}{:>12}{:>14}{:>12.0}",
            format!("{scheme:?}"),
            db.bytes_appended as f64 / 1e6,
            st.redone,
            el.as_micros(),
            db.bytes_appended as f64 / 600.0
        );
    }
    let (l, ph, py) = (
        per_update[&(Scheme::Logical as u8)],
        per_update[&(Scheme::Physiological as u8)],
        per_update[&(Scheme::Physical as u8)],
    );
    assert!(
        l < ph && ph < py,
        "logical < physiological < physical bytes per small update: {l} {ph} {py}"
    );
    assert!(py > 100.0 * ph, "a page image dwarfs a slot-level record");
}

pub fn logical_hazards() {
    println!("-- logical logging hazards");
    let wl = vec![
        TxSpec {
            ops: vec![Op::SetSeq(0)],
            abort: true,
        }, // consumes sequence number 1 and rolls back
        TxSpec {
            ops: vec![Op::SetSeq(1), Op::Add(1, 10)],
            abort: false,
        },
    ];
    for resolve in [false, true] {
        let mut db = Db::new(Scheme::Logical, Ck::None, 1, None, false);
        db.resolve = resolve;
        db.run(&wl).ok().unwrap();
        let img = db.image();
        let (pages, _) = recover(&img, Scheme::Logical, resolve);
        let ok = flatten(&pages) == flatten(&db.mem);
        println!(
            "   log raw SetSeq: {:<5} -> live value {}, replayed value {}  ({})",
            !resolve,
            db.mem[0].v[1],
            pages[0].v[1],
            if ok { "same" } else { "DIVERGED" }
        );
        assert_eq!(
            ok, resolve,
            "raw nondeterministic commands diverge on replay; resolved values do not"
        );
    }
    // replaying a logical log twice double-applies (the log has no page LSN); physiological redo is idempotent
    let mut db = Db::new(Scheme::Logical, Ck::None, 1, None, false);
    db.run(&[TxSpec {
        ops: vec![Op::Add(5, 7)],
        abort: false,
    }])
    .ok()
    .unwrap();
    let img = db.image();
    let mut once = img.disk.pages.clone();
    let mut seq = 0;
    for r in &img.log {
        if let Rec::Logic { ops, .. } = r {
            ops.iter().for_each(|&o| replay_cmd(&mut once, &mut seq, o));
        }
    }
    let mut twice = once.clone();
    for r in &img.log {
        if let Rec::Logic { ops, .. } = r {
            ops.iter()
                .for_each(|&o| replay_cmd(&mut twice, &mut seq, o));
        }
    }
    assert_eq!(
        (once[0].v[5], twice[0].v[5]),
        (7, 14),
        "logical replay is not idempotent: needs a consistent snapshot"
    );
    let mut dbp = Db::new(Scheme::Physiological, Ck::None, 1, None, false);
    dbp.run(&[TxSpec {
        ops: vec![Op::Add(5, 7)],
        abort: false,
    }])
    .ok()
    .unwrap();
    let img = dbp.image();
    let (pages, _) = recover(&img, Scheme::Physiological, true);
    let again = Image {
        disk: Disk {
            pages: pages.clone(),
            master: None,
        },
        log: img.log.clone(),
    };
    let (pages2, st2) = recover(&again, Scheme::Physiological, true);
    assert_eq!((pages[0].v[5], pages2[0].v[5], st2.redone), (7, 7, 0));
    println!(
        "   logical replay twice: 7 -> 14 (double apply); physiological redo twice: 7 -> 7 (page LSN skips everything)"
    );
}

pub fn checkpoint_points_demo() {
    println!("-- redo start point of a fuzzy checkpoint");
    let dpt: BTreeMap<usize, u64> = [(3, 120), (1, 95), (7, 140)].into_iter().collect();
    let (redo, scan) = redo_points(&dpt, &[80, 130], 150);
    println!(
        "   dirty pages recLSN {{p3:120, p1:95, p7:140}}, active txns first LSN {{80, 130}}: redo starts at {redo}, log kept from {scan}"
    );
    assert_eq!((redo, scan), (95, 80));
    assert_eq!(
        redo_points(&BTreeMap::new(), &[], 150),
        (150, 150),
        "nothing dirty and nobody active: start at the checkpoint"
    );
}
