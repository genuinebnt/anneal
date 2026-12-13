//! A sketch of replication: followers copy the leader, and the high watermark is the smallest log end among the
//! in-sync replicas. Consumers only see data below it, so whatever a consumer saw survives a leader failover.

use std::collections::BTreeSet;

use crate::Record;

pub(crate) struct Replicated {
    pub(crate) logs: Vec<Vec<Record>>,
    pub(crate) alive: Vec<bool>,
    pub(crate) isr: BTreeSet<usize>,
    pub(crate) leader: usize,
    pub(crate) hw: u64,
}

impl Replicated {
    pub(crate) fn new(n: usize) -> Self {
        Replicated {
            logs: vec![vec![]; n],
            alive: vec![true; n],
            isr: (0..n).collect(),
            leader: 0,
            hw: 0,
        }
    }
    pub(crate) fn append(&mut self, v: u64) {
        let offset = self.logs[self.leader].len() as u64;
        self.logs[self.leader].push(Record {
            offset,
            ts: v,
            key: None,
            value: Some(v),
        });
    }
    fn advance_hw(&mut self) {
        let min = self.isr.iter().map(|&i| self.logs[i].len()).min().unwrap() as u64;
        self.hw = self.hw.max(min); // never moves backwards
    }
    /// a follower fetches up to n records from the leader; once fully caught up it (re)joins the ISR
    pub(crate) fn replicate(&mut self, f: usize, n: usize) {
        if f == self.leader || !self.alive[f] {
            return;
        }
        for _ in 0..n {
            if let Some(&r) = self.logs[self.leader].get(self.logs[f].len()) {
                self.logs[f].push(r);
            }
        }
        if self.logs[f].len() == self.logs[self.leader].len() {
            self.isr.insert(f);
        }
        self.advance_hw();
    }
    /// a slow follower is dropped from the ISR (replica.lag.time.max.ms) so it cannot stall the high watermark
    pub(crate) fn drop_from_isr(&mut self, f: usize) {
        if f != self.leader && self.isr.remove(&f) {
            self.advance_hw();
        }
    }
    /// false if it would leave no in-sync replica to take over (we refuse unclean leader election)
    pub(crate) fn crash(&mut self, i: usize) -> bool {
        if !self.alive[i]
            || (i == self.leader && self.isr.len() == 1)
            || self.isr.len() == 1 && self.isr.contains(&i)
        {
            return false;
        }
        self.alive[i] = false;
        self.isr.remove(&i);
        if i == self.leader {
            self.leader = *self.isr.iter().next().unwrap();
            let end = self.logs[self.leader].len();
            for j in 0..self.logs.len() {
                // ISR followers longer than the new leader, and out-of-sync ones, drop their possibly divergent
                // (uncommitted) tail; real Kafka detects this with leader epochs
                let keep = if self.isr.contains(&j) {
                    end
                } else {
                    self.hw as usize
                };
                self.logs[j].truncate(keep);
            }
        }
        self.advance_hw();
        true
    }
    /// a restarted replica truncates to the high watermark, then catches up as a normal follower
    pub(crate) fn restart(&mut self, i: usize) {
        if !self.alive[i] {
            self.alive[i] = true;
            self.logs[i].truncate(self.hw as usize);
        }
    }
    pub(crate) fn fetch(&self, from: u64, max: usize) -> &[Record] {
        let log = &self.logs[self.leader];
        let end = (self.hw as usize).min(from as usize + max).min(log.len());
        log.get(from as usize..end).unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_high_watermark_waits_for_every_in_sync_replica() {
        let mut r = Replicated::new(3);
        (0..4).for_each(|v| r.append(v));
        r.replicate(1, 4);
        assert_eq!(r.hw, 0, "follower 2 has nothing yet");
        r.drop_from_isr(2);
        assert_eq!(
            r.hw, 4,
            "a slow follower dropped from the ISR no longer holds it back"
        );
    }

    #[test]
    fn the_last_in_sync_replica_cannot_crash() {
        let mut r = Replicated::new(2);
        r.drop_from_isr(1);
        assert!(!r.crash(0), "no unclean leader election");
    }
}
