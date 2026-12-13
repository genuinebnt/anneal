//! Updating one table of counters from several threads in three ways. On one NUMA node the cost left is cache-line traffic
//! and routing; the extra cost of remote memory on a multi-node machine comes on top and is not measured here.

use perf_measure::rng::Rng;
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::mpsc;


#[repr(align(64))]
#[derive(Default)]
pub struct Slot(pub AtomicU64);

/// Shared-everything: every thread adds to the same slots.
pub fn shared(keys: usize, threads: usize, ops: &[Vec<u64>]) -> Vec<u64> {
    let table: Vec<Slot> = (0..keys).map(|_| Slot::default()).collect();
    std::thread::scope(|s| {
        for t in 0..threads {
            let (table, my) = (&table, &ops[t]);
            s.spawn(move || {
                for &k in my {
                    table[k as usize].0.fetch_add(1, Relaxed);
                }
            });
        }
    });
    table.iter().map(|s| s.0.load(Relaxed)).collect()
}

/// Partitioned with delegation: slot k belongs to thread k % threads. A thread applies its own keys directly and sends
/// the others, in batches, to their owner, which applies them with plain stores.
pub fn delegated(keys: usize, threads: usize, ops: &[Vec<u64>], batch: usize) -> Vec<u64> {
    let (txs, rxs): (Vec<_>, Vec<_>) = (0..threads).map(|_| mpsc::channel::<Vec<u64>>()).unzip();
    let mut parts: Vec<Vec<u64>> = vec![];
    std::thread::scope(|s| {
        let hs: Vec<_> = rxs
            .into_iter()
            .enumerate()
            .map(|(t, rx)| {
                let txs = txs.clone();
                let my = &ops[t];
                s.spawn(move || {
                    let mut local = vec![0u64; keys.div_ceil(threads) + 1];
                    let mut out: Vec<Vec<u64>> = vec![Vec::with_capacity(batch); threads];
                    let apply = |local: &mut Vec<u64>, k: u64| local[k as usize / threads] += 1;
                    for &k in my {
                        let owner = k as usize % threads;
                        if owner == t {
                            apply(&mut local, k);
                        } else {
                            out[owner].push(k);
                            if out[owner].len() >= batch {
                                txs[owner].send(std::mem::replace(&mut out[owner], Vec::with_capacity(batch))).unwrap();
                            }
                        }
                        // drain what others sent to us while we run
                        while let Ok(b) = rx.try_recv() {
                            for k in b {
                                apply(&mut local, k);
                            }
                        }
                    }
                    for (o, b) in out.into_iter().enumerate() {
                        if !b.is_empty() {
                            txs[o].send(b).unwrap();
                        }
                    }
                    drop(txs);
                    (t, local, rx)
                })
            })
            .collect();
        drop(txs);
        // after all producers finish, drain the rest in the main thread
        let mut res: Vec<(usize, Vec<u64>, mpsc::Receiver<Vec<u64>>)> = hs.into_iter().map(|h| h.join().unwrap()).collect();
        for (t, local, rx) in res.iter_mut() {
            let _ = t;
            while let Ok(b) = rx.try_recv() {
                for k in b {
                    local[k as usize / threads] += 1;
                }
            }
        }
        res.sort_by_key(|x| x.0);
        parts = res.into_iter().map(|x| x.1).collect();
    });
    (0..keys).map(|k| parts[k % threads][k / threads]).collect()
}

/// The upper bound: every thread only ever touches keys it owns, so no routing and no shared line.
pub fn owned(keys: usize, threads: usize, ops: &[Vec<u64>]) -> Vec<u64> {
    let mut parts: Vec<Vec<u64>> = vec![];
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let my = &ops[t];
                s.spawn(move || {
                    let mut local = vec![0u64; keys.div_ceil(threads) + 1];
                    for &k in my {
                        assert_eq!(k as usize % threads, t, "owned() needs pre-partitioned ops");
                        local[k as usize / threads] += 1;
                    }
                    local
                })
            })
            .collect();
        parts = hs.into_iter().map(|h| h.join().unwrap()).collect();
    });
    (0..keys).map(|k| parts[k % threads][k / threads]).collect()
}

/// Operations for each thread: `uniform` keys over the table, or `hot` skew sending 80% of ops to 1% of the keys.
pub fn make_ops(keys: usize, threads: usize, per_thread: usize, hot: bool, owned_only: bool, seed: u64) -> Vec<Vec<u64>> {
    (0..threads)
        .map(|t| {
            let mut r = Rng(seed + t as u64);
            (0..per_thread)
                .map(|_| {
                    let mut k = if hot && r.below(100) < 80 { r.below((keys as u64 / 100).max(1)) } else { r.below(keys as u64) };
                    if owned_only {
                        k = k / threads as u64 * threads as u64 + t as u64;
                        if k >= keys as u64 {
                            k = t as u64;
                        }
                    }
                    k
                })
                .collect()
        })
        .collect()
}

pub fn expected(keys: usize, ops: &[Vec<u64>]) -> Vec<u64> {
    let mut v = vec![0u64; keys];
    for o in ops {
        for &k in o {
            v[k as usize] += 1;
        }
    }
    v
}
