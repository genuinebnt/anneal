//! A replica: P partitions, each with a store and a lock manager, and the scheduler that runs a batch of the log on them.
use crate::Rng;
use crate::cluster::Calvin;
use crate::locks::{LockManager, Mode};
use crate::txn::{Key, Outcome, Txn, run_proc};
use std::collections::{BTreeMap, HashMap};

pub fn part_of(key: Key, parts: usize) -> usize {
    ((key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) % parts as u64) as usize
}

/// How the scheduler issues lock requests. Only `LogOrder` is Calvin.
#[derive(Clone, Copy, Debug)]
pub enum Admission {
    /// every transaction asks for all its locks, in log order, on every partition. Deadlock free, and the result is the serial result.
    LogOrder,
    /// one global order, but not the log's: serializable, yet a different serial order from the log, so replicas using different seeds diverge
    Permuted(u64),
    /// every partition has its own order: the wait-for graph can have a cycle, and the batch can stop for good
    PerPartitionPermuted(u64),
}

#[derive(Debug, PartialEq)]
pub struct Deadlock {
    pub stuck: usize,
}

#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub txns: u64,
    pub committed: u64,
    pub aborted: u64,
    pub restarted: u64,
    pub single_partition: u64,
    pub multi_partition: u64,
    /// read values sent between partitions: each partition that holds reads sends them to every other partition that writes
    pub messages: u64,
    /// what two-phase commit would add for the same multi-partition transactions: prepare, vote, commit and ack to each other participant
    pub two_pc_messages: u64,
}

pub struct Replica {
    pub parts: usize,
    stores: Vec<HashMap<Key, i64>>,
    locks: Vec<LockManager>,
    pub epochs_done: usize,
    pub outcomes: Vec<Outcome>,
    pub stats: Stats,
}

impl Replica {
    pub fn new(parts: usize) -> Replica {
        assert!(parts >= 1);
        Replica {
            parts,
            stores: (0..parts).map(|_| HashMap::new()).collect(),
            locks: (0..parts).map(|_| LockManager::default()).collect(),
            epochs_done: 0,
            outcomes: Vec::new(),
            stats: Stats::default(),
        }
    }

    pub fn load(&mut self, initial: &BTreeMap<Key, i64>) {
        for (&k, &v) in initial {
            self.stores[part_of(k, self.parts)].insert(k, v);
        }
    }

    pub fn get(&self, key: Key) -> i64 {
        self.stores[part_of(key, self.parts)].get(&key).copied().unwrap_or(0)
    }

    pub fn snapshot(&self) -> BTreeMap<Key, i64> {
        self.stores.iter().flat_map(|s| s.iter().map(|(&k, &v)| (k, v))).collect()
    }

    pub fn max_queue(&self) -> usize {
        self.locks.iter().map(|l| l.max_queue).max().unwrap_or(0)
    }

    /// Run every epoch of the log up to `to_epoch` that this replica has not run yet.
    pub fn catch_up(&mut self, cal: &Calvin, to_epoch: usize, adm: Admission, seed: u64) -> Result<(), Deadlock> {
        while self.epochs_done < to_epoch {
            let batch = cal.epoch(self.epochs_done);
            self.run_batch(batch, adm, seed.wrapping_add(self.epochs_done as u64))?;
            self.epochs_done += 1;
        }
        Ok(())
    }

    /// Run one batch. `seed` picks which ready transaction goes next: a replica's thread timing, which must not matter.
    pub fn run_batch(&mut self, batch: &[Txn], adm: Admission, seed: u64) -> Result<(), Deadlock> {
        let n = batch.len();
        let mut rng = Rng(seed ^ 0xA5A5_5A5A);
        // the lock set of each transaction: writes exclusive, reads shared unless also written
        let sets: Vec<Vec<(Key, Mode)>> = batch
            .iter()
            .map(|t| {
                let mut s: Vec<(Key, Mode)> = t.writes.iter().map(|&k| (k, Mode::X)).collect();
                for &k in &t.reads {
                    if !t.writes.contains(&k) {
                        s.push((k, Mode::S));
                    }
                }
                s.sort_by_key(|e| e.0);
                s
            })
            .collect();
        let mut missing: Vec<usize> = sets.iter().map(|s| s.len()).collect();
        let mut ready: Vec<usize> = Vec::new();
        let request = |me: &mut Replica, t: usize, only_part: Option<usize>, missing: &mut Vec<usize>, ready: &mut Vec<usize>| {
            for &(k, m) in &sets[t] {
                let p = part_of(k, me.parts);
                if only_part.is_some_and(|q| q != p) {
                    continue;
                }
                if me.locks[p].request(t, k, m) {
                    missing[t] -= 1;
                    if missing[t] == 0 {
                        ready.push(t);
                    }
                }
            }
        };
        match adm {
            Admission::LogOrder => {
                for t in 0..n {
                    request(self, t, None, &mut missing, &mut ready);
                }
            }
            Admission::Permuted(s) => {
                for t in shuffled(n, s) {
                    request(self, t, None, &mut missing, &mut ready);
                }
            }
            Admission::PerPartitionPermuted(s) => {
                for p in 0..self.parts {
                    for t in shuffled(n, s.wrapping_add(p as u64 * 7919)) {
                        request(self, t, Some(p), &mut missing, &mut ready);
                    }
                }
            }
        }
        // a transaction with an empty lock set (no reads, no writes) never appears in a queue; none of our procedures is empty
        let mut outs: Vec<Option<Outcome>> = vec![None; n];
        let mut done = 0;
        while done < n {
            if ready.is_empty() {
                // leave the lock tables clean so the replica can be inspected; a real system would be wedged here
                self.locks = (0..self.parts).map(|_| LockManager::default()).collect();
                return Err(Deadlock { stuck: n - done });
            }
            let t = ready.swap_remove(rng.below(ready.len()));
            outs[t] = Some(self.execute(&batch[t]));
            done += 1;
            for &(k, _) in &sets[t] {
                let p = part_of(k, self.parts);
                for w in self.locks[p].release(t, k) {
                    missing[w] -= 1;
                    if missing[w] == 0 {
                        ready.push(w);
                    }
                }
            }
        }
        debug_assert!(self.locks.iter().all(|l| l.is_idle()));
        // outcomes are recorded in log order, whatever order they ran in
        self.outcomes.extend(outs.into_iter().map(|o| o.unwrap()));
        Ok(())
    }

    /// Run one transaction that holds all its locks: gather the reads from their partitions, run the procedure, write to the owners.
    fn execute(&mut self, t: &Txn) -> Outcome {
        let reads: HashMap<Key, i64> = t.reads.iter().map(|&k| (k, self.get(k))).collect();
        let (outcome, writes) = run_proc(t, &|k| reads[&k]);
        let mut touched: Vec<usize> = t.reads.iter().chain(&t.writes).map(|&k| part_of(k, self.parts)).collect();
        touched.sort();
        touched.dedup();
        let mut active: Vec<usize> = t.writes.iter().map(|&k| part_of(k, self.parts)).collect();
        active.sort();
        active.dedup();
        let mut readers: Vec<usize> = t.reads.iter().map(|&k| part_of(k, self.parts)).collect();
        readers.sort();
        readers.dedup();
        for &r in &readers {
            self.stats.messages += active.iter().filter(|&&a| a != r).count() as u64;
        }
        self.stats.txns += 1;
        if touched.len() == 1 {
            self.stats.single_partition += 1;
        } else {
            self.stats.multi_partition += 1;
            self.stats.two_pc_messages += 4 * (touched.len() as u64 - 1);
        }
        match outcome {
            Outcome::Committed => self.stats.committed += 1,
            Outcome::Aborted(_) => self.stats.aborted += 1,
            Outcome::Restart => self.stats.restarted += 1,
        }
        for (k, v) in writes {
            let p = part_of(k, self.parts);
            self.stores[p].insert(k, v);
        }
        outcome
    }
}

fn shuffled(n: usize, seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let mut r = Rng(seed ^ 0x1234_5678_9ABC_DEF1);
    for i in (1..n).rev() {
        v.swap(i, r.below(i + 1));
    }
    v
}
