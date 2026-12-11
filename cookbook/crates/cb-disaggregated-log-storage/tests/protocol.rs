use disaggregated_log_storage::segment::*;
use disaggregated_log_storage::volume::*;
use std::collections::HashMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn rand_op(r: &mut Rng) -> (u32, Op) {
    let page = r.below(8) as u32;
    let slot = r.below(8) as u8;
    if r.below(2) == 0 {
        (page, Op::Add { slot, delta: 1 + r.below(100) })
    } else {
        (page, Op::Set { slot, val: r.below(1000) })
    }
}

/// The oracle: ops[i] is the operation at LSN i + 1. Replays them in order with no storage involved.
fn oracle(ops: &[(u32, Op)], upto: Lsn) -> HashMap<u32, Page> {
    let mut m: HashMap<u32, Page> = HashMap::new();
    for (page, op) in ops.iter().take(upto as usize) {
        apply(m.entry(*page).or_insert([0; 8]), op);
    }
    m
}

fn page_of(m: &HashMap<u32, Page>, p: u32) -> Page {
    m.get(&p).copied().unwrap_or([0; 8])
}

fn subsets(k: usize) -> Vec<Vec<usize>> {
    (0u32..64).filter(|m| m.count_ones() as usize == k).map(|m| (0..N).filter(|i| m >> i & 1 == 1).collect()).collect()
}

#[test]
fn quorum_arithmetic() {
    // Every write quorum meets every read quorum, and every two write quorums meet.
    for w in subsets(WRITE_Q) {
        for r in subsets(READ_Q) {
            assert!(w.iter().any(|x| r.contains(x)), "{w:?} {r:?}");
        }
        for w2 in subsets(WRITE_Q) {
            assert!(w.iter().any(|x| w2.contains(x)));
        }
    }
    // One fewer in the write quorum breaks the second guarantee: two disjoint groups of 3 exist.
    assert!(subsets(3).iter().any(|a| subsets(3).iter().any(|b| a.iter().all(|x| !b.contains(x)))));
}

#[test]
fn zone_failures_match_the_table() {
    let mut v = Volume::new(1);
    let mut p = Primary::new(1);
    v.fail_zone(1);
    let l = p.write(&mut v, 0, Op::Set { slot: 0, val: 5 }, true).unwrap();
    assert!(p.commit(&mut v, l, 5).is_ok(), "four segments are enough");
    v.fail_segment(0);
    let l = p.write(&mut v, 0, Op::Set { slot: 0, val: 6 }, true).unwrap();
    assert_eq!(p.commit(&mut v, l, 5), Err(WriteError::NoQuorum), "three segments cannot commit");
    assert_eq!(p.read(&mut v, 0, p.vdl).unwrap()[0], 5, "but they can still serve reads of what was committed");
}

#[test]
fn segment_is_idempotent_and_order_independent() {
    let mut r = Rng(5);
    let ops: Vec<(u32, Op)> = (0..200).map(|_| rand_op(&mut r)).collect();
    let recs: Vec<Record> = ops.iter().enumerate().map(|(i, (p, o))| Record { lsn: i as u64 + 1, page: *p, op: *o, cpl: true }).collect();
    let mut shuffled = recs.clone();
    for i in (1..shuffled.len()).rev() {
        shuffled.swap(i, r.below(i as u64 + 1) as usize);
    }
    let mut s = Segment::default();
    for rec in shuffled.iter().chain(shuffled.iter().take(80)) {
        s.put(*rec, 1).unwrap();
        assert!(s.scl <= 200);
    }
    assert_eq!(s.scl, 200);
    let want = oracle(&ops, 200);
    for p in 0..8 {
        assert_eq!(s.read_page(p, 200).unwrap(), page_of(&want, p));
    }
    // A hole stops the SCL, and a read past it is refused rather than answered wrongly.
    let mut h = Segment::default();
    for rec in recs.iter().filter(|r| r.lsn != 50) {
        h.put(*rec, 1).unwrap();
    }
    assert_eq!(h.scl, 49);
    assert_eq!(h.read_page(0, 60), Err(SegError::NotReady));
    assert!(h.read_page(0, 49).is_ok());
}

#[test]
fn every_page_at_every_lsn_matches_the_oracle() {
    let mut v = Volume::new(3);
    let mut p = Primary::new(1);
    let mut r = Rng(9);
    let mut ops = vec![];
    for _ in 0..300 {
        let (pg, op) = rand_op(&mut r);
        ops.push((pg, op));
        p.write(&mut v, pg, op, true).unwrap();
    }
    p.commit(&mut v, 300, 3).unwrap();
    for lsn in (0..=300).step_by(7) {
        let want = oracle(&ops, lsn);
        for pg in 0..8 {
            assert_eq!(p.read(&mut v, pg, lsn).unwrap(), page_of(&want, pg), "page {pg} at {lsn}");
        }
    }
    assert_eq!(p.read(&mut v, 0, 301), Err(ReadError::AboveVdl));
}

#[test]
fn lossy_network_converges_with_resends_and_gossip() {
    let mut v = Volume::new(21);
    v.drop_pct = 40;
    let mut p = Primary::new(1);
    let mut r = Rng(2);
    let mut ops = vec![];
    for _ in 0..200 {
        let (pg, op) = rand_op(&mut r);
        ops.push((pg, op));
        p.write(&mut v, pg, op, true).unwrap();
    }
    p.commit(&mut v, 200, 200).unwrap();
    assert_eq!(p.vdl, 200);
    v.gossip();
    for s in &v.segs {
        assert_eq!(s.scl, 200, "gossip fills every gap");
    }
    let want = oracle(&ops, 200);
    for s in 0..N {
        for pg in 0..8 {
            assert_eq!(v.segs[s].read_page(pg, 200).unwrap(), page_of(&want, pg), "segment {s}");
        }
    }
}

#[test]
fn vdl_stops_at_a_consistency_point() {
    // A mini-transaction of two records (a page split writes both halves). Record 3 is durable, record 4 never arrives.
    let mut v = Volume::new(4);
    let mut p = Primary::new(1);
    p.write(&mut v, 1, Op::Set { slot: 0, val: 10 }, false).unwrap();
    p.write(&mut v, 2, Op::Set { slot: 0, val: 20 }, true).unwrap();
    p.write(&mut v, 1, Op::Set { slot: 0, val: 11 }, false).unwrap(); // first half of the split
    assert_eq!((p.vcl, p.vdl), (3, 2), "the VCL moved, the VDL did not");
    assert_eq!(p.read(&mut v, 1, 3), Err(ReadError::AboveVdl), "half a split is never shown");
    v.drop_pct = 100;
    let _ = p.write(&mut v, 3, Op::Set { slot: 0, val: 30 }, true); // second half is lost
    v.drop_pct = 0;
    let mut np = Primary::recover(&mut v).unwrap();
    assert_eq!(np.vdl, 2, "recovery cuts the half-finished mini-transaction");
    for i in 0..N {
        assert_eq!(v.segs[i].max_lsn(), 2);
    }
    assert_eq!(np.read(&mut v, 1, 2).unwrap()[0], 10);
    let l = np.write(&mut v, 1, Op::Set { slot: 0, val: 12 }, true).unwrap();
    assert_eq!(l, 3, "the cut LSNs are reused");
    np.commit(&mut v, l, 3).unwrap();
    assert_eq!(np.read(&mut v, 1, 3).unwrap()[0], 12);
}

#[test]
fn a_recovered_primary_fences_the_old_one() {
    let mut v = Volume::new(6);
    let mut old = Primary::new(1);
    let l = old.write(&mut v, 0, Op::Add { slot: 0, delta: 1 }, true).unwrap();
    old.commit(&mut v, l, 3).unwrap();
    // The new primary can reach only three segments, which is the smallest read quorum.
    v.fail_segment(3);
    v.fail_segment(4);
    v.fail_segment(5);
    let mut np = Primary::recover(&mut v).unwrap();
    assert_eq!(np.epoch, 2);
    v.down.clear(); // the partition heals: the old primary can now reach all six
    let r = old.write(&mut v, 0, Op::Add { slot: 0, delta: 1000 }, true);
    assert_eq!(r, Err(WriteError::Fenced));
    // Even if it had been fast enough to reach the three segments that were cut off, three acks are not a quorum.
    let mut v2 = Volume::new(6);
    let mut old2 = Primary::new(1);
    let l = old2.write(&mut v2, 0, Op::Add { slot: 0, delta: 1 }, true).unwrap();
    old2.commit(&mut v2, l, 3).unwrap();
    for i in 0..3 {
        v2.fail_segment(i);
    }
    let _np2 = Primary::recover(&mut v2).unwrap(); // fenced segments 3, 4, 5
    v2.down.clear();
    for i in 3..6 {
        v2.fail_segment(i); // the old primary sees only 0, 1, 2, which hold the old epoch
    }
    let l = old2.write(&mut v2, 0, Op::Add { slot: 0, delta: 1000 }, true).unwrap_or(0);
    assert!(old2.commit(&mut v2, l, 5).is_err(), "three acks are never durable");
    // The new primary carries on.
    let l = np.write(&mut v, 0, Op::Add { slot: 0, delta: 1 }, true).unwrap();
    np.commit(&mut v, l, 5).unwrap();
    assert_eq!(np.read(&mut v, 0, l).unwrap()[0], 2);
}

#[test]
fn recovery_needs_a_read_quorum() {
    let mut v = Volume::new(8);
    for i in 0..4 {
        v.fail_segment(i);
    }
    assert!(matches!(Primary::recover(&mut v), Err(ReadError::Unavailable)));
}

#[test]
fn a_segment_that_was_down_catches_up_and_forgets_stray_records() {
    let mut v = Volume::new(10);
    let mut p = Primary::new(1);
    let mut ops = vec![];
    for i in 0..20u64 {
        ops.push((0u32, Op::Set { slot: 0, val: i }));
        p.write(&mut v, 0, ops[i as usize].1, true).unwrap();
    }
    p.commit(&mut v, 20, 3).unwrap();
    // Segment 5 goes down holding a stray record 21 (Set 777) that the old primary never made durable.
    v.segs[5].put(Record { lsn: 22, page: 0, op: Op::Set { slot: 0, val: 777 }, cpl: true }, 1).unwrap();
    v.fail_segment(5);
    let mut np = Primary::recover(&mut v).unwrap();
    assert_eq!(np.vdl, 20);
    for i in 0..3u64 {
        let l = np.write(&mut v, 0, Op::Set { slot: 1, val: 100 + i }, true).unwrap();
        ops.push((0, Op::Set { slot: 1, val: 100 + i }));
        np.commit(&mut v, l, 3).unwrap();
    }
    // LSN 22 is now a real, different record on the others. Segment 5 returns and must drop its stray one first.
    v.restore_segment(5);
    assert!(!v.segs[5].records.contains_key(&22));
    v.gossip();
    let want = oracle(&ops, 23);
    for s in 0..N {
        assert_eq!(v.segs[s].scl, 23, "segment {s}");
        assert_eq!(v.segs[s].read_page(0, 23).unwrap(), page_of(&want, 0));
    }
}

#[test]
fn coalesce_and_gc_do_not_change_answers_and_bound_replay() {
    let mut v = Volume::new(12);
    let mut p = Primary::new(1);
    let mut r = Rng(77);
    let mut ops = vec![];
    for _ in 0..400 {
        let (pg, op) = rand_op(&mut r);
        ops.push((pg, op));
        p.write(&mut v, pg, op, true).unwrap();
    }
    p.commit(&mut v, 400, 3).unwrap();
    let read_all = |v: &mut Volume, p: &Primary, from: Lsn| -> Vec<Page> {
        let mut out = vec![];
        for lsn in (from..=400).step_by(13) {
            for pg in 0..8 {
                out.push(p.read(v, pg, lsn).unwrap());
            }
        }
        out
    };
    let before = read_all(&mut v, &p, 0);
    v.coalesce();
    assert_eq!(read_all(&mut v, &p, 0), before, "images change nothing");
    let applied0: u64 = v.segs.iter().map(|s| s.applied_for_reads).sum();
    for pg in 0..8 {
        p.read(&mut v, pg, 400).unwrap();
    }
    assert_eq!(v.segs.iter().map(|s| s.applied_for_reads).sum::<u64>(), applied0, "a read at the coalesced LSN replays nothing");
    // GC below 200: reads at or above are identical, reads below are refused, and the log shrank.
    let kept = before.len();
    let size0: usize = v.segs[0].records.len();
    v.gc(200);
    assert!(v.segs[0].records.len() < size0);
    assert_eq!(p.read(&mut v, 0, 199), Err(ReadError::Unavailable));
    let want = oracle(&ops, 250);
    for pg in 0..8 {
        assert_eq!(p.read(&mut v, pg, 250).unwrap(), page_of(&want, pg));
    }
    assert!(kept > 0);
    // After GC a new recovery still finds the right end of the log.
    let np = Primary::recover(&mut v).unwrap();
    assert_eq!(np.vdl, 400);
}

#[test]
fn chaos_no_acknowledged_commit_is_lost_and_pages_match_the_oracle() {
    for seed in 1..=40u64 {
        let mut r = Rng(seed * 7919);
        let mut v = Volume::new(seed);
        v.drop_pct = r.below(30);
        let mut p = Primary::new(1);
        let mut ops: Vec<(u32, Op)> = vec![];
        let mut acked: Vec<Lsn> = vec![];
        let mut recoveries = 0;
        for step in 0..400 {
            match r.below(100) {
                0..=4 => {
                    let i = r.below(N as u64) as usize;
                    if v.down.len() < 3 {
                        v.fail_segment(i);
                    }
                }
                5..=9 => {
                    let i = r.below(N as u64) as usize;
                    v.restore_segment(i);
                }
                10..=12 => v.gossip(),
                13..=14 => v.coalesce(),
                15..=16 => {
                    // The primary crashes. Everything it had not committed may or may not survive; what it did commit must.
                    let mut np = match Primary::recover(&mut v) {
                        Ok(np) => np,
                        Err(_) => continue,
                    };
                    recoveries += 1;
                    assert!(acked.iter().all(|&l| l <= np.vdl), "seed {seed}: an acknowledged commit was cut");
                    ops.truncate(np.vdl as usize);
                    // The old primary may not even notice (every message to it was dropped) but it can never get a commit.
                    let stale = p.write(&mut v, 0, Op::Add { slot: 0, delta: 1 }, true);
                    if let Ok(l) = stale {
                        assert!(p.commit(&mut v, l, 5).is_err(), "seed {seed}: the old primary committed after recovery");
                    }
                    p = std::mem::replace(&mut np, Primary::new(0));
                    // The fenced old primary's record may have landed nowhere durable; nothing to do.
                }
                _ => {
                    let (pg, op) = rand_op(&mut r);
                    let lsn = match p.write(&mut v, pg, op, r.below(4) != 0) {
                        Ok(l) => l,
                        Err(_) => continue,
                    };
                    assert_eq!(lsn as usize, ops.len() + 1, "seed {seed} step {step}");
                    ops.push((pg, op));
                    if r.below(3) == 0 && p.commit(&mut v, lsn, 20).is_ok() {
                        acked.push(lsn);
                    }
                }
            }
        }
        // Final check: bring everything back, recover once more, and compare every page to the oracle.
        for i in 0..N {
            v.restore_segment(i);
        }
        v.drop_pct = 0;
        let mut np = Primary::recover(&mut v).unwrap();
        assert!(acked.iter().all(|&l| l <= np.vdl), "seed {seed}");
        ops.truncate(np.vdl as usize);
        v.gossip();
        for lsn in [np.vdl / 3, np.vdl / 2, np.vdl] {
            let want = oracle(&ops, lsn);
            for pg in 0..8 {
                assert_eq!(np.read(&mut v, pg, lsn).unwrap(), page_of(&want, pg), "seed {seed} page {pg} lsn {lsn}");
            }
        }
        let _ = (&mut np, recoveries);
    }
}

#[test]
fn recovery_repairs_segments_that_missed_records() {
    let mut v = Volume::new(31);
    v.drop_pct = 40;
    let mut p = Primary::new(1);
    for i in 0..100u64 {
        p.write(&mut v, (i % 4) as u32, Op::Add { slot: 0, delta: 1 }, true).unwrap();
    }
    p.commit(&mut v, 100, 200).unwrap();
    assert!(v.segs.iter().any(|s| s.scl < 100), "the lossy network left some segment behind");
    v.drop_pct = 0;
    let np = Primary::recover(&mut v).unwrap();
    assert_eq!(np.vdl, 100);
    for (i, s) in v.segs.iter().enumerate() {
        assert_eq!(s.scl, 100, "segment {i} is complete after recovery, with no gossip");
    }
}

#[test]
fn the_readme_recovery_trace() {
    // Seven records, consistency points at 1, 2, 4 and 7. Which segment holds which record:
    //   r1-r3: S0..S4    r4: S0..S3    r5: S0 S1 S2    r6: S0 S1    r7: S0
    // The primary dies. S0, S3 and S4 are unreachable; recovery reads S1, S2 and S5.
    let cpl = |l: u64| matches!(l, 1 | 2 | 4 | 7);
    let holders: [&[usize]; 7] = [&[0, 1, 2, 3, 4], &[0, 1, 2, 3, 4], &[0, 1, 2, 3, 4], &[0, 1, 2, 3], &[0, 1, 2], &[0, 1], &[0]];
    let mut v = Volume::new(1);
    for (i, hs) in holders.iter().enumerate() {
        let lsn = i as u64 + 1;
        for &h in *hs {
            v.segs[h].put(Record { lsn, page: 0, op: Op::Add { slot: 0, delta: 1 }, cpl: cpl(lsn) }, 1).unwrap();
        }
    }
    for d in [0, 3, 4] {
        v.fail_segment(d);
    }
    let np = Primary::recover(&mut v).unwrap();
    assert_eq!((np.epoch, np.vdl, np.vcl), (2, 4, 4));
    for s in [1, 2, 5] {
        assert_eq!((v.segs[s].scl, v.segs[s].max_lsn()), (4, 4), "S{s}");
    }
    // S0 comes back holding r5, r6 and r7; it learns the cut before it serves anything.
    v.restore_segment(0);
    assert_eq!(v.segs[0].max_lsn(), 4);
    assert_eq!(v.segs[0].epoch, 2);
    // S3 and S4 held r1-r4 and r1-r3: they are behind, not wrong, and gossip completes them.
    v.restore_segment(3);
    v.restore_segment(4);
    v.gossip();
    assert!(v.segs.iter().all(|s| s.scl == 4));
}
