//! Exchange operators move rows between threads. HASH-PARTITION sends equal keys to one consumer, BROADCAST copies a
//! small table to every consumer, and GATHER-MERGE k-way merges sorted runs on one thread. SAMPLE SORT range-partitions
//! by sampled splitters, so no serial merge is left.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::sync::mpsc;
use std::thread;

use crate::hash_build::h;
use crate::morsels::Morsels;
use crate::tables::Lineitem;

const BATCH: usize = 512;

/// HASH-PARTITION exchange feeding an aggregation. Producers scan morsels and route (orderkey, revenue) by hash to consumer
/// channels (bounded: a slow consumer back-pressures producers). Equal keys always reach the SAME consumer, so consumers
/// aggregate privately and the final "merge" is a mere union of disjoint maps. Returns the result and rows moved.
pub(crate) fn exchange_hash_agg(
    li: &Lineitem,
    producers: usize,
    consumers: usize,
) -> (BTreeMap<u32, u64>, usize) {
    let (txs, rxs): (Vec<_>, Vec<_>) = (0..consumers)
        .map(|_| mpsc::sync_channel::<Vec<(u32, u64)>>(4))
        .unzip();
    let q = Morsels::new(li.orderkey.len(), 1024);
    let (qr, lr) = (&q, li);
    thread::scope(|s| {
        let cons: Vec<_> = rxs
            .into_iter()
            .map(|rx| {
                s.spawn(move || {
                    let mut m: HashMap<u32, u64> = HashMap::new();
                    for batch in rx {
                        for (k, v) in batch {
                            *m.entry(k).or_insert(0) += v;
                        }
                    }
                    m
                })
            })
            .collect();
        let prods: Vec<_> = (0..producers)
            .map(|_| {
                let txs = txs.clone();
                s.spawn(move || {
                    let mut bufs: Vec<Vec<(u32, u64)>> = vec![Vec::new(); consumers];
                    let mut moved = 0;
                    while let Some(r) = qr.take() {
                        for i in r {
                            let d = h(lr.orderkey[i]) % consumers;
                            bufs[d].push((lr.orderkey[i], lr.price[i] * (100 - lr.disc[i])));
                            if bufs[d].len() == BATCH {
                                moved += BATCH;
                                txs[d].send(std::mem::take(&mut bufs[d])).unwrap();
                            }
                        }
                    }
                    for (d, b) in bufs.into_iter().enumerate() {
                        moved += b.len();
                        if !b.is_empty() {
                            txs[d].send(b).unwrap();
                        }
                    }
                    moved
                })
            })
            .collect();
        drop(txs); // consumers see end-of-stream only when EVERY sender (including this original) is gone
        let moved = prods.into_iter().map(|p| p.join().unwrap()).sum();
        let mut out = BTreeMap::new();
        for c in cons {
            for (k, v) in c.join().unwrap() {
                assert!(
                    out.insert(k, v).is_none(),
                    "hash exchange must keep each key at a single consumer"
                );
            }
        }
        (out, moved)
    })
}

/// BROADCAST exchange: the small side is copied to every consumer; the large side is NOT moved, each consumer probes its own
/// morsels. Rows moved = |small| * consumers, versus |small| + |large| for a shuffle (hash both sides).
pub(crate) fn broadcast_join_sum(
    li: &Lineitem,
    small: &[(u32, u32)],
    consumers: usize,
) -> (u64, usize) {
    let (txs, rxs): (Vec<_>, Vec<_>) = (0..consumers)
        .map(|_| mpsc::sync_channel::<Vec<(u32, u32)>>(4))
        .unzip();
    let q = Morsels::new(li.orderkey.len(), 1024);
    let qr = &q;
    thread::scope(|s| {
        let cons: Vec<_> = rxs
            .into_iter()
            .map(|rx| {
                s.spawn(move || {
                    let mut tab: HashMap<u32, u32> = HashMap::new();
                    for b in rx {
                        tab.extend(b);
                    }
                    let mut sum = 0u64;
                    while let Some(r) = qr.take() {
                        for i in r {
                            if tab.contains_key(&li.orderkey[i]) {
                                sum += li.price[i] * (100 - li.disc[i]);
                            }
                        }
                    }
                    sum
                })
            })
            .collect();
        for chunk in small.chunks(BATCH) {
            for tx in &txs {
                tx.send(chunk.to_vec()).unwrap();
            }
        }
        drop(txs);
        (
            cons.into_iter().map(|c| c.join().unwrap()).sum(),
            small.len() * consumers,
        )
    })
}

/// GATHER-MERGE exchange: each worker sorts its slice locally and ships the sorted run; the gatherer k-way merges them with a
/// heap. The order inside every stream is preserved, but this final merge is a single thread (Amdahl again).
pub(crate) fn gather_merge_sort(data: &[u64], workers: usize) -> Vec<u64> {
    let (tx, rx) = mpsc::channel::<Vec<u64>>();
    let per = data.len().div_ceil(workers.max(1)).max(1);
    thread::scope(|s| {
        for chunk in data.chunks(per) {
            let tx = tx.clone();
            s.spawn(move || {
                let mut run = chunk.to_vec();
                run.sort_unstable();
                tx.send(run).unwrap();
            });
        }
        drop(tx);
    });
    let runs: Vec<Vec<u64>> = rx.into_iter().collect();
    let mut heap: BinaryHeap<Reverse<(u64, usize, usize)>> = BinaryHeap::new();
    for (r, run) in runs.iter().enumerate() {
        if let Some(&v) = run.first() {
            heap.push(Reverse((v, r, 0)));
        }
    }
    let mut out = Vec::with_capacity(data.len());
    while let Some(Reverse((v, r, i))) = heap.pop() {
        out.push(v);
        if let Some(&nx) = runs[r].get(i + 1) {
            heap.push(Reverse((nx, r, i + 1)));
        }
    }
    out
}

/// SAMPLE SORT: (1) sample and pick workers-1 splitters, (2) every worker range-partitions its slice into `workers` buckets
/// (a range exchange), (3) worker b sorts bucket b gathered from all workers, (4) concatenate in bucket order. Any monotone
/// bucket function keeps the output sorted; good splitters only decide how EVEN the buckets are (heavy duplicates unbalance
/// them but never break correctness).
pub(crate) fn sample_sort(data: &[u64], workers: usize) -> Vec<u64> {
    if workers <= 1 || data.len() < 64 {
        let mut v = data.to_vec();
        v.sort_unstable();
        return v;
    }
    let step = (data.len() / (workers * 32)).max(1);
    let mut sample: Vec<u64> = data.iter().step_by(step).copied().collect();
    sample.sort_unstable();
    let splitters: Vec<u64> = (1..workers)
        .map(|i| sample[i * sample.len() / workers])
        .collect();
    let bucket = |x: u64| splitters.partition_point(|&s| s <= x);
    let per = data.len().div_ceil(workers);
    // Phase 1: scatter. scattered[w][b] = rows of worker w's slice that belong to bucket b.
    let scattered: Vec<Vec<Vec<u64>>> = thread::scope(|s| {
        let hs: Vec<_> = data
            .chunks(per)
            .map(|chunk| {
                let bucket = &bucket;
                s.spawn(move || {
                    let mut b = vec![Vec::new(); workers];
                    for &x in chunk {
                        b[bucket(x)].push(x);
                    }
                    b
                })
            })
            .collect();
        hs.into_iter().map(|x| x.join().unwrap()).collect()
    });
    // Phase 2: each bucket is gathered and sorted independently, in parallel.
    let sorted: Vec<Vec<u64>> = thread::scope(|s| {
        let hs: Vec<_> = (0..workers)
            .map(|b| {
                let scattered = &scattered;
                s.spawn(move || {
                    let mut v: Vec<u64> = scattered
                        .iter()
                        .flat_map(|w| w[b].iter().copied())
                        .collect();
                    v.sort_unstable();
                    v
                })
            })
            .collect();
        hs.into_iter().map(|x| x.join().unwrap()).collect()
    });
    sorted.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_sort_survives_all_equal_keys() {
        let data = vec![7u64; 1000];
        assert_eq!(sample_sort(&data, 4), data);
    }

    #[test]
    fn gather_merge_keeps_duplicates_across_runs() {
        let data = vec![3, 1, 3, 2, 1, 3, 0, 2];
        assert_eq!(gather_merge_sort(&data, 3), vec![0, 1, 1, 2, 2, 3, 3, 3]);
        assert_eq!(gather_merge_sort(&[], 3), Vec::<u64>::new());
    }
}
