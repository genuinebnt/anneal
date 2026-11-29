//! The concurrent checks: eight threads on disjoint keys, checked against per-thread models, then eight threads on the
//! same hot keys, where every insert writes a unique token and each key's log must be linearizable.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::checks::{OPS_PER_THREAD, Rng, THREADS};
use crate::epoch::Ctx;
use crate::tree::BwTree;

/// Eight threads x 25 000 operations, each on its own residue class of keys, each checked against its own model.
pub fn disjoint_concurrent() {
    let mut t = BwTree::new();
    let models: Vec<BTreeMap<u64, u64>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..THREADS)
            .map(|tid| {
                let t = &t;
                s.spawn(move || {
                    let mut ctx = Ctx::new(tid);
                    let (mut rng, mut m) = (Rng(1000 + tid as u64), BTreeMap::new());
                    for i in 0..OPS_PER_THREAD as u64 {
                        let k = rng.below(6000) * THREADS as u64 + tid as u64; // this thread's private residue class
                        match rng.below(100) {
                            0..=44 => assert_eq!(t.upsert(&mut ctx, k, i), m.insert(k, i)),
                            45..=64 => assert_eq!(t.remove(&mut ctx, k), m.remove(&k)),
                            _ => assert_eq!(t.get(&mut ctx, k), m.get(&k).copied()),
                        }
                    }
                    t.drain(&mut ctx);
                    m
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut ctx = Ctx::new(0);
    let expect: BTreeMap<u64, u64> = models.into_iter().flatten().collect();
    let (all, pages) = t.scan_all(&mut ctx);
    assert_eq!(
        all,
        expect.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
        "final contents equal the sequential model"
    );
    for (k, v) in expect.iter().step_by(7) {
        assert_eq!(t.get(&mut ctx, *k), Some(*v));
    }
    println!(
        "disjoint ranges: {} keys in {pages} leaf pages after {} ops",
        expect.len(),
        THREADS * OPS_PER_THREAD
    );
    t.report("disjoint");
    t.assert_bounds();
    t.drain(&mut ctx);
    let (a, f) = t.shutdown();
    assert_eq!(a, f);
}

#[derive(Clone, Copy)]
enum Op {
    Ins { token: u64, prev: Option<u64> },
    Del { prev: Option<u64> },
    Get { seen: Option<u64> },
}

/// Eight threads x 25 000 operations on 1500 shared hot keys; every key's log must be linearizable, and nothing leaks.
pub fn overlapping_linearizable() {
    let mut t = BwTree::new();
    let logs: Vec<Vec<(u64, Op)>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..THREADS)
            .map(|tid| {
                let t = &t;
                s.spawn(move || {
                    let mut ctx = Ctx::new(tid);
                    let mut rng = Rng(5000 + tid as u64 * 7919);
                    let mut log = Vec::with_capacity(OPS_PER_THREAD);
                    for i in 0..OPS_PER_THREAD as u64 {
                        let k = rng.below(1500); // every thread hits the same hot keys
                        let op = match rng.below(100) {
                            0..=39 => {
                                let token = ((tid as u64) << 32) | (i + 1); // unique per insert
                                Op::Ins {
                                    token,
                                    prev: t.upsert(&mut ctx, k, token),
                                }
                            }
                            40..=64 => Op::Del {
                                prev: t.remove(&mut ctx, k),
                            },
                            _ => Op::Get {
                                seen: t.get(&mut ctx, k),
                            },
                        };
                        log.push((k, op));
                    }
                    t.drain(&mut ctx);
                    log
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut ctx = Ctx::new(0);
    let (all, _) = t.scan_all(&mut ctx);
    let final_state: HashMap<u64, u64> = all.into_iter().collect();
    let mut by_key: HashMap<u64, Vec<Op>> = HashMap::new();
    for log in &logs {
        for &(k, op) in log {
            by_key.entry(k).or_default().push(op);
        }
    }
    let mut checked = 0;
    for (k, ops) in &by_key {
        // Each key is a register whose states are None or Some(unique token). A state-changing op consumes the state it
        // observed. Linearizability implies: every consumed token was written, consumed at most once; None-states
        // (initial + one per successful delete) are consumed by at most one inserting op; the one unconsumed state is the final one.
        let written: HashSet<u64> = ops
            .iter()
            .filter_map(|o| {
                if let Op::Ins { token, .. } = o {
                    Some(*token)
                } else {
                    None
                }
            })
            .collect();
        let mut consumed: HashMap<u64, usize> = HashMap::new();
        let (mut ins_on_none, mut del_hits) = (0usize, 0usize);
        for op in ops {
            match *op {
                Op::Ins { prev: None, .. } => ins_on_none += 1,
                Op::Ins { prev: Some(p), .. } => *consumed.entry(p).or_default() += 1,
                Op::Del { prev: Some(p) } => {
                    del_hits += 1;
                    *consumed.entry(p).or_default() += 1;
                }
                Op::Del { prev: None } => {}
                Op::Get { seen: Some(p) } => {
                    assert!(written.contains(&p), "key {k}: read a token nobody wrote")
                }
                Op::Get { seen: None } => {}
            }
        }
        for (tok, n) in &consumed {
            assert!(written.contains(tok), "key {k}: consumed unknown token");
            assert_eq!(
                *n, 1,
                "key {k}: token {tok:#x} consumed {n} times (lost or duplicated update)"
            );
        }
        let unconsumed: Vec<u64> = written
            .iter()
            .copied()
            .filter(|t| !consumed.contains_key(t))
            .collect();
        match final_state.get(k) {
            Some(v) => {
                assert_eq!(
                    unconsumed,
                    vec![*v],
                    "key {k}: final value must be the one unconsumed write"
                );
                assert_eq!(ins_on_none, 1 + del_hits);
            }
            None => {
                assert!(
                    unconsumed.is_empty(),
                    "key {k}: deleted at the end but a write was never consumed"
                );
                assert_eq!(ins_on_none, del_hits, "key {k}: None-state accounting");
            }
        }
        checked += 1;
    }
    for k in final_state.keys() {
        assert!(by_key.contains_key(k));
    }
    println!(
        "overlapping hot keys: {checked} per-key logs linearizable, {} keys alive at the end",
        final_state.len()
    );
    t.report("overlap");
    t.assert_bounds();
    t.drain(&mut ctx);
    let (a, f) = t.shutdown();
    assert_eq!(a, f, "no leak, no double free");
    println!("  memory: {a} records allocated, {f} freed (epoch reclamation + shutdown)");
}
