use std::collections::BTreeMap;
use wisckey_kv_separation::db::*;
use wisckey_kv_separation::lsm::{Config, Entry};
use wisckey_kv_separation::vlog::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn value(r: &mut Rng, max: u64) -> Vec<u8> {
    let n = r.below(max + 1) as usize;
    let b = r.next() as u8;
    (0..n).map(|i| b.wrapping_add(i as u8)).collect()
}

fn opts(threshold: usize) -> Options {
    Options { threshold, lsm: Config::tiny() }
}

const MODES: [usize; 3] = [0, 24, usize::MAX];

#[derive(Clone)]
enum Op {
    Put(u64, Vec<u8>),
    Del(u64),
}

fn apply(m: &mut BTreeMap<u64, Vec<u8>>, op: &Op) {
    match op {
        Op::Put(k, v) => {
            m.insert(*k, v.clone());
        }
        Op::Del(k) => {
            m.remove(k);
        }
    }
}

fn check_all(db: &mut Db, m: &BTreeMap<u64, Vec<u8>>, keys: u64, ctx: &str) {
    for k in 0..keys {
        assert_eq!(db.get(k).unwrap().as_ref(), m.get(&k), "{ctx}: key {k}");
    }
    for start in [0, keys / 3, keys - 2] {
        let (got, _) = db.scan(start, 17, ScanMode::Sorted).unwrap();
        let want: Vec<(u64, Vec<u8>)> = m.range(start..).take(17).map(|(k, v)| (*k, v.clone())).collect();
        assert_eq!(got, want, "{ctx}: scan from {start}");
    }
}

#[test]
fn log_records_round_trip_and_catch_damage() {
    let mut l = Vlog::default();
    let recs: Vec<(u64, Kind, Vec<u8>)> = vec![(1, Kind::Put, b"hello".to_vec()), (0, Kind::Put, vec![]), (u64::MAX, Kind::Delete, vec![]), (7, Kind::Put, vec![9; 5000])];
    let offs: Vec<u64> = recs.iter().map(|(k, kind, v)| l.append(*k, *kind, v)).collect();
    for ((k, kind, v), &o) in recs.iter().zip(&offs) {
        let r = l.read(o).unwrap();
        assert_eq!((r.key, r.kind, &r.value), (*k, *kind, v));
    }
    assert_eq!(l.read(offs[0]).unwrap().next, offs[1]);
    // flip every byte of the first record in turn: the checksum (or the length check) must notice
    for i in 0..(OVERHEAD + 5) as u64 {
        let mut c = l.clone();
        c.corrupt(i);
        assert!(c.read(0).is_err(), "byte {i} damaged and not noticed");
    }
    // cut inside the last record: everything before it reads, the last is torn
    let cut = offs[3] + 100;
    l.sync();
    let mut c = l.clone();
    c.truncate_to(cut);
    assert!(c.read(offs[2]).is_ok());
    assert_eq!(c.read(offs[3]), Err(ReadError::Torn));
    // reclaimed space cannot be read
    l.discard_before(offs[1]);
    assert_eq!(l.read(offs[0]), Err(ReadError::Freed));
    assert!(l.read(offs[1]).is_ok());
}

#[test]
fn the_store_matches_a_btreemap_through_compactions_in_every_mode() {
    for mode in MODES {
        for seed in 1..=6u64 {
            let mut r = Rng(seed * 31);
            let mut db = Db::new(opts(mode));
            let mut m = BTreeMap::new();
            for i in 0..3000 {
                let k = r.below(150);
                let op = if r.below(5) == 0 { Op::Del(k) } else { Op::Put(k, value(&mut r, 60)) };
                match &op {
                    Op::Put(k, v) => db.put(*k, v, r.below(2) == 0),
                    Op::Del(k) => db.delete(*k, false),
                }
                apply(&mut m, &op);
                if i % 500 == 499 {
                    check_all(&mut db, &m, 150, &format!("mode {mode} seed {seed} op {i}"));
                }
            }
            assert!(db.lsm.stats.compactions > 10, "the tiny configuration forces many compactions");
            assert!(db.lsm.levels.len() >= 2, "and more than one level");
            db.flush();
            check_all(&mut db, &m, 150, &format!("mode {mode} seed {seed} end"));
        }
    }
}

#[test]
fn tombstones_are_dropped_at_the_bottom_and_stay_dead() {
    let mut db = Db::new(opts(0));
    db.put(5, b"five", true);
    db.flush();
    db.delete(5, true);
    for k in 100..400 {
        db.put(k, &[7; 40], true); // enough churn to push the tombstone to the bottom level
    }
    db.flush();
    assert_eq!(db.get(5).unwrap(), None);
    let c = db.crash(0);
    let mut db = Db::recover(c);
    assert_eq!(db.get(5).unwrap(), None, "a dropped tombstone must not resurrect the key");
}

#[test]
fn a_crash_loses_only_the_unsynced_tail_and_recovery_replays_the_log() {
    for mode in MODES {
        for seed in 1..=40u64 {
            let mut r = Rng(seed * 7919);
            let mut db = Db::new(opts(mode));
            let mut ops: Vec<(Op, u64)> = vec![]; // each change with the log offset where its record ends
            for _round in 0..5 {
                for _ in 0..(20 + r.below(200)) {
                    match r.below(12) {
                        0 => db.flush(),
                        1 => {
                            db.gc_chunk(200 + r.below(2000), None).unwrap();
                        }
                        2 => {
                            let k = r.below(60);
                            db.delete(k, r.below(3) == 0);
                            ops.push((Op::Del(k), db.vlog.end()));
                        }
                        _ => {
                            let (k, v) = (r.below(60), value(&mut r, 80));
                            db.put(k, &v, r.below(3) == 0);
                            ops.push((Op::Put(k, v), db.vlog.end()));
                        }
                    }
                }
                let keep = r.below(400);
                let survive = (db.vlog.synced() + keep).min(db.vlog.end());
                let mut want = BTreeMap::new();
                for (op, end) in &ops {
                    if *end <= survive {
                        apply(&mut want, op);
                    }
                }
                ops.retain(|(_, end)| *end <= survive);
                let c = db.crash(keep);
                db = Db::recover(c);
                check_all(&mut db, &want, 60, &format!("mode {mode} seed {seed}"));
                assert_eq!(db.vlog.end(), survive.min(db.vlog.end()));
            }
        }
    }
}

#[test]
fn garbage_collection_survives_a_crash_at_every_step() {
    for crash in [GcCrash::AfterCopy, GcCrash::AfterTree] {
        for seed in 1..=15u64 {
            let mut r = Rng(seed * 101);
            let mut db = Db::new(opts(0));
            let mut m = BTreeMap::new();
            for k in 0..40 {
                let v = value(&mut r, 50);
                db.put(k, &v, true); // written once, so these records stay live at the oldest end of the log
                m.insert(k, v);
            }
            for _ in 0..1500 {
                let (k, v) = (r.below(20), value(&mut r, 50)); // keys 0 to 19 are overwritten again and again
                db.put(k, &v, true);
                m.insert(k, v);
            }
            db.flush();
            let (rep, crashed) = db.gc_chunk(3000, Some(crash)).unwrap();
            assert!(rep.copied > 0, "{crash:?}: the chunk had live records to copy");
            let mut db = Db::recover(crashed.expect("the crash fired"));
            check_all(&mut db, &m, 40, &format!("{crash:?} seed {seed}"));
            // and collection simply carries on from where the tail was
            for _ in 0..20 {
                db.gc_chunk(3000, None).unwrap();
            }
            check_all(&mut db, &m, 40, &format!("{crash:?} seed {seed} after more gc"));
        }
    }
}

#[test]
fn garbage_collection_reclaims_dead_values_and_keeps_live_ones() {
    let mut r = Rng(5);
    let mut db = Db::new(Options { threshold: 0, lsm: Config { mem_limit: 8192, l0_runs: 3, base_cap: 32768, ratio: 4 } });
    let mut m = BTreeMap::new();
    for _ in 0..6000 {
        let (k, v) = (r.below(100), vec![r.next() as u8; 100]);
        db.put(k, &v, false);
        m.insert(k, v);
    }
    db.flush();
    let before = db.vlog.size();
    let live = db.live_log_bytes();
    assert!(before > 20 * live, "100 keys overwritten 60 times each: the log is mostly garbage ({before} vs {live})");
    while db.tail < db.lsm.flushed_head {
        db.gc_chunk(8192, None).unwrap();
        assert!(db.tail <= db.lsm.flushed_head, "collection never passes the flush point");
    }
    assert!(db.vlog.size() < 3 * live, "after collection the log holds roughly the live data: {} vs {live}", db.vlog.size());
    assert!(db.io.gc_copied < db.io.gc_freed / 5, "copied {} of {} freed", db.io.gc_copied, db.io.gc_freed);
    check_all(&mut db, &m, 100, "after gc");
    // unflushed writes after the flush point are still protected by the log
    for k in 0..10 {
        db.put(k, b"new", true);
        m.insert(k, b"new".to_vec());
    }
    db.gc_chunk(1 << 20, None).unwrap();
    let mut db = Db::recover(db.crash(0));
    check_all(&mut db, &m, 100, "crash after gc");
}

#[test]
fn recovery_work_is_the_size_of_the_memtable_not_of_the_database() {
    let mut db = Db::new(Options { threshold: 0, lsm: Config { mem_limit: 16384, l0_runs: 4, base_cap: 65536, ratio: 10 } });
    for k in 0..20_000u64 {
        db.put(k, &[1; 100], true);
    }
    let total = db.vlog.end();
    let c = db.crash(0);
    let db = Db::recover(c);
    assert!(total > 2_000_000);
    assert!(db.io.replayed_bytes < 100_000 && db.io.replayed_bytes * 20 < total, "replayed {} of {total}", db.io.replayed_bytes);
}

#[test]
fn separating_values_cuts_write_amplification() {
    let run = |threshold| {
        let mut r = Rng(3);
        let mut db = Db::new(Options { threshold, lsm: Config { mem_limit: 64 << 10, l0_runs: 4, base_cap: 512 << 10, ratio: 10 } });
        let mut user = 0u64;
        for _ in 0..8000 {
            let k = r.below(1 << 40);
            db.put(k, &[r.next() as u8; 1024], false);
            user += 8 + 1024;
        }
        db.flush();
        let (t, l) = db.bytes_written();
        (t, l, user)
    };
    let (bt, bl, user) = run(usize::MAX);
    let (wt, wl, user2) = run(0);
    assert_eq!(user, user2);
    let (base, wisc) = ((bt + bl) as f64 / user as f64, (wt + wl) as f64 / user as f64);
    assert!(base > 3.0 * wisc, "baseline {base:.1}x, separated {wisc:.1}x");
    assert!(wisc < 2.0, "the value log written once plus small tables: {wisc:.2}x");
    assert!(wt * 20 < bt, "the tables hold pointers: {wt} vs {bt}");
}

#[test]
fn range_scans_pay_a_random_read_per_value_unless_the_log_is_in_key_order() {
    let build = |sequential: bool, threshold| {
        let mut r = Rng(9);
        let mut db = Db::new(Options { threshold, lsm: Config { mem_limit: 32 << 10, l0_runs: 4, base_cap: 256 << 10, ratio: 10 } });
        let mut keys: Vec<u64> = (0..20_000).collect();
        if !sequential {
            for i in (1..keys.len()).rev() {
                keys.swap(i, r.below(i as u64 + 1) as usize);
            }
        }
        for k in keys {
            db.put(k, &[k as u8; 100], false);
        }
        db.flush();
        db
    };
    let mut seq = build(true, 0);
    let mut rnd = build(false, 0);
    let mut inline = build(false, usize::MAX);
    let (a, ra) = seq.scan(5000, 200, ScanMode::Sorted).unwrap();
    let (b, rb) = rnd.scan(5000, 200, ScanMode::Sorted).unwrap();
    let (c, rc) = inline.scan(5000, 200, ScanMode::Sorted).unwrap();
    assert_eq!((a.len(), b.len(), c.len()), (200, 200, 200));
    assert_eq!(a, b);
    assert_eq!(b, c);
    assert!(ra <= 3, "loaded in key order, the values are contiguous: {ra} requests");
    assert!(rb > 100, "loaded in random order, they are scattered: {rb} requests");
    assert_eq!(rc, 0, "the baseline reads them out of the tables");
    let (_, plain) = rnd.scan(5000, 200, ScanMode::Plain).unwrap();
    assert_eq!(plain, 200, "unsorted, one request per value");
    assert!(rb < plain, "sorting merges neighbours: {rb} < {plain}");
}

#[test]
fn pointers_that_lead_nowhere_are_reported() {
    let mut db = Db::new(opts(0));
    db.put(1, b"a", true);
    db.put(2, b"b", true);
    db.flush();
    // point key 1 at key 2's record: the key stored in the record disagrees
    let Some(Entry::Ptr { off, len }) = db.lsm.get(2) else { panic!() };
    db.lsm.put(1, Entry::Ptr { off, len });
    assert_eq!(db.get(1), Err(DbError::Corrupt("pointer leads to another record")));
}

#[test]
fn edge_values() {
    for mode in MODES {
        let mut db = Db::new(opts(mode));
        db.put(0, b"", true);
        db.put(u64::MAX, &vec![3; 10_000], true);
        db.put(1, b"x", true);
        db.flush();
        assert_eq!(db.get(0).unwrap(), Some(vec![]));
        assert_eq!(db.get(u64::MAX).unwrap().unwrap().len(), 10_000);
        let (all, _) = db.scan(0, 10, ScanMode::Plain).unwrap();
        assert_eq!(all.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1, u64::MAX]);
        let mut db = Db::recover(db.crash(0));
        assert_eq!(db.get(u64::MAX).unwrap().unwrap().len(), 10_000);
    }
}

#[test]
fn neighbouring_blocks_are_read_as_one_request() {
    // every record is exactly one block long and the log starts at 0, so record i is block i: adjacent but never overlapping
    let mut db = Db::new(Options { threshold: 0, lsm: Config { mem_limit: 1 << 20, l0_runs: 4, base_cap: 1 << 22, ratio: 10 } });
    for k in 0..50u64 {
        db.put(k, &vec![k as u8; 4096 - OVERHEAD], true);
    }
    let (rows, sorted) = db.scan(0, 50, ScanMode::Sorted).unwrap();
    assert_eq!(rows.len(), 50);
    assert_eq!(sorted, 1, "fifty adjacent blocks are one sequential read");
    assert_eq!(db.scan(0, 50, ScanMode::Plain).unwrap().1, 50);
}
