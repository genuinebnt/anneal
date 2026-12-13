//! The simulated network: it loses, duplicates, reorders and partitions messages, then heals and runs reliable
//! anti-entropy until every replica has everything.

use std::collections::BTreeSet;

use crate::ids::{Id, Rep, Rng};
use crate::registers::Policy;
use crate::replica::{Msg, Replica};
use crate::seq::Seq;

pub(crate) struct Sim<L: Seq> {
    pub(crate) reps: Vec<Replica<L>>,
    net: Vec<Msg<L::Node>>,
    side: Option<Vec<bool>>,
    pub(crate) rng: Rng,
    runs: Vec<Vec<Id>>,
    lost: usize,
    duplicated: usize,
}
impl<L: Seq> Sim<L> {
    pub(crate) fn new(seed: u64, n: usize, policy: Policy) -> Self {
        let ids: Vec<Rep> = (1..=n as u32).collect();
        let reps = ids
            .iter()
            .map(|i| {
                Replica::new(
                    *i,
                    ids.iter().copied().filter(|p| p != i).collect(),
                    policy,
                    seed,
                )
            })
            .collect();
        Sim {
            reps,
            net: vec![],
            side: None,
            rng: Rng::new(seed ^ 0xABCD),
            runs: vec![],
            lost: 0,
            duplicated: 0,
        }
    }
    fn blocked(&self, a: usize, b: usize) -> bool {
        self.side.as_ref().is_some_and(|s| s[a] != s[b])
    }
    fn send(&mut self, a: usize, b: usize) {
        let m = self.reps[a].make_msg(self.reps[b].id);
        if self.blocked(a, b) || self.rng.chance(10) {
            self.lost += 1;
            return;
        }
        if self.rng.chance(15) {
            self.net.push(m.clone());
            self.duplicated += 1;
        }
        self.net.push(m);
    }
    fn deliver_one(&mut self) {
        if self.net.is_empty() {
            return;
        }
        let i = self.rng.below(self.net.len()); // random pick = arbitrary reordering
        let m = self.net.swap_remove(i);
        let to = self.reps.iter().position(|r| r.id == m.to).unwrap();
        self.reps[to].receive(&m);
    }
    pub(crate) fn step(&mut self) {
        let n = self.reps.len();
        let a = self.rng.below(n);
        for r in &mut self.reps {
            r.now += 1 + (self.rng.next() % 3);
        }
        match self.rng.below(100) {
            0..=44 => self.reps[a].random_op(),
            45..=52 => {
                let k = 2 + self.rng.below(4);
                let run = self.reps[a].typing_run(k);
                self.runs.push(run);
            }
            53..=78 => {
                let b = (a + 1 + self.rng.below(n - 1)) % n;
                self.send(a, b);
            }
            79..=92 => self.deliver_one(),
            93..=95 => {
                self.side = if self.side.is_some() {
                    None
                } else {
                    Some((0..n).map(|_| self.rng.chance(50)).collect())
                };
            }
            96..=97 => {
                self.reps[a].gc(false);
            }
            _ => {
                self.reps[a].purge_stable_dead();
            }
        }
    }
    /// Heal the partition and run reliable all-pairs anti-entropy until every replica has everything.
    pub(crate) fn drain(&mut self) {
        self.side = None;
        self.net.clear();
        for round in 0..20 {
            for a in 0..self.reps.len() {
                for b in 0..self.reps.len() {
                    if a != b {
                        let m = self.reps[a].make_msg(self.reps[b].id);
                        self.reps[b].receive(&m);
                    }
                }
            }
            let v0 = &self.reps[0].vv;
            if round > 0
                && self
                    .reps
                    .iter()
                    .all(|r| &r.vv == v0 && r.pending.is_empty())
            {
                return;
            }
        }
        panic!("did not converge in 20 rounds");
    }
    pub(crate) fn assert_converged(&self, what: &str) {
        let (r0, p) = (&self.reps[0], self.reps[0].policy);
        for r in &self.reps[1..] {
            assert_eq!(
                r0.doc.view(p),
                r.doc.view(p),
                "{what}: views diverged between replica {} and {}",
                r0.id,
                r.id
            );
            assert_eq!(
                r0.doc.list.visible(),
                r.doc.list.visible(),
                "{what}: list order diverged"
            );
            assert_eq!(
                r0.doc.completions(),
                r.doc.completions(),
                "{what}: counter diverged"
            );
        }
        let vis = r0.doc.list.visible();
        assert_eq!(
            vis.len(),
            vis.iter().collect::<BTreeSet<_>>().len(),
            "{what}: duplicate element in list"
        );
    }
    /// Every replica's sequential typing run keeps its internal order in the final list (intention preservation).
    pub(crate) fn assert_runs_ordered(&self) {
        let vis = self.reps[0].doc.list.visible();
        for run in &self.runs {
            let pos: Vec<usize> = run
                .iter()
                .filter_map(|id| vis.iter().position(|x| x == id))
                .collect();
            assert!(
                pos.windows(2).all(|w| w[0] < w[1]),
                "typing run order violated: {run:?} at {pos:?}"
            );
        }
    }
    pub(crate) fn tombstones(&self) -> usize {
        self.reps
            .iter()
            .map(|r| r.doc.list.total() - r.doc.list.visible().len())
            .sum()
    }
}
