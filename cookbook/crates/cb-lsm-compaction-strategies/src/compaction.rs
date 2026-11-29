//! The four compaction policies. Each one receives the newly flushed run and decides which runs to merge: leveled
//! (one run per level), lazy leveling (tiered levels with a leveled last level), size-tiered (buckets of similar
//! size) and FIFO (never merge, drop the oldest).

use crate::T;
use crate::sst::Sst;
use crate::tree::Tree;

impl Tree {
    fn ensure(&mut self, i: usize) {
        while self.levels.len() <= i {
            self.levels.push(Vec::new());
        }
    }
    pub(crate) fn leveled_push(&mut self, i: usize, run: Sst) {
        self.ensure(i);
        let merged = match self.levels[i].pop() {
            None => Some(run), // moving a run into an empty level is free (a "trivial move")
            Some(old) => self.merge_to_sst(vec![run, old]),
        };
        if let Some(s) = merged {
            if s.entries.len() > Tree::cap(i) {
                self.leveled_push(i + 1, s)
            } else {
                self.levels[i].push(s)
            }
        }
    }
    pub(crate) fn lazy_push(&mut self, i: usize, run: Sst) {
        self.ensure(i + 1);
        let is_last = self.levels[i + 1..].iter().all(|l| l.is_empty());
        if is_last {
            let merged = match self.levels[i].pop() {
                None => Some(run),
                Some(old) => self.merge_to_sst(vec![run, old]),
            };
            if let Some(s) = merged {
                if s.entries.len() > Tree::cap(i) {
                    self.lazy_push(i + 1, s)
                } else {
                    self.levels[i].push(s)
                }
            }
        } else {
            self.levels[i].insert(0, run); // tiered level: just accumulate runs
            if self.levels[i].len() >= T {
                let all = std::mem::take(&mut self.levels[i]);
                if let Some(s) = self.merge_to_sst(all) {
                    self.lazy_push(i + 1, s);
                }
            }
        }
    }
    /// Cassandra-style buckets: sizes within [0.5, 1.5] of the bucket average are "similar".
    pub(crate) fn pick_bucket(&self) -> Option<Vec<usize>> {
        let mut idx: Vec<usize> = (0..self.levels[0].len()).collect();
        idx.sort_by_key(|&i| self.levels[0][i].entries.len());
        let mut bucket: Vec<usize> = Vec::new();
        let mut buckets: Vec<Vec<usize>> = Vec::new();
        for i in idx {
            let n = self.levels[0][i].entries.len() as f64;
            let avg = bucket
                .iter()
                .map(|&j| self.levels[0][j].entries.len() as f64)
                .sum::<f64>()
                / bucket.len().max(1) as f64;
            if bucket.is_empty() || (n >= 0.5 * avg && n <= 1.5 * avg) {
                bucket.push(i);
            } else {
                buckets.push(std::mem::take(&mut bucket));
                bucket.push(i);
            }
        }
        buckets.push(bucket);
        buckets.into_iter().find(|b| b.len() >= T).map(|mut b| {
            b.truncate(32);
            b
        })
    }
    pub(crate) fn tiered_add(&mut self, s: Sst) {
        self.levels[0].push(s);
        while let Some(mut group) = self.pick_bucket() {
            group.sort_unstable_by(|a, b| b.cmp(a));
            let runs: Vec<Sst> = group
                .into_iter()
                .map(|i| self.levels[0].swap_remove(i))
                .collect();
            if let Some(s) = self.merge_to_sst(runs) {
                self.levels[0].push(s);
            }
        }
    }
    pub(crate) fn fifo_add(&mut self, s: Sst, cap: usize, ttl: Option<u64>) {
        self.levels[0].push(s);
        loop {
            let total: usize = self.levels[0].iter().map(|s| s.entries.len()).sum();
            let oldest = (0..self.levels[0].len())
                .min_by_key(|&i| self.levels[0][i].max_seq)
                .unwrap();
            let expired = ttl.is_some_and(|t| self.seq - self.levels[0][oldest].max_seq > t);
            if self.levels[0].len() > 1 && (total > cap || expired) {
                let gone = self.levels[0].swap_remove(oldest);
                self.cutoff = self.cutoff.max(gone.max_seq);
                self.dropped_tables += 1;
            } else {
                break;
            }
        }
    }
    pub fn major_compact(&mut self) {
        let all: Vec<Sst> = std::mem::take(&mut self.levels)
            .into_iter()
            .flatten()
            .collect();
        self.levels = vec![Vec::new()];
        if let Some(s) = self.merge_to_sst(all) {
            self.levels[0].push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{M, Policy, Tree};

    fn fill(policy: Policy, writes: u64) -> Tree {
        let mut t = Tree::new(policy);
        for i in 0..writes {
            t.put(2 * (i * 7919 % 3000));
        }
        t
    }

    #[test]
    fn leveled_keeps_one_run_per_level() {
        let t = fill(Policy::Leveled, 30 * M as u64);
        assert!(t.levels.iter().all(|l| l.len() <= 1));
        assert!(t.levels.len() >= 2, "the data outgrew level 0");
        t.check_invariants();
    }

    #[test]
    fn fifo_drops_the_oldest_table_over_its_cap_and_never_merges() {
        let mut t = fill(
            Policy::Fifo {
                cap: 4 * M,
                ttl: None,
            },
            20 * M as u64,
        );
        assert!(t.run_count() <= 4 && t.dropped_tables > 0);
        assert_eq!(t.st.compact_written, 0);
        t.check_invariants();
        assert_eq!(
            t.get(0),
            None,
            "the first key written was in a dropped table"
        );
    }

    #[test]
    fn a_major_compaction_leaves_one_run_and_no_tombstones() {
        let mut t = fill(Policy::SizeTiered, 10 * M as u64);
        for k in (0..200).map(|i| 2 * i) {
            t.delete(k);
        }
        t.flush();
        t.major_compact();
        assert_eq!((t.run_count(), t.tombstones()), (1, 0));
    }
}
