//! Consumer groups: the two assignors (range and round robin), the group's membership, generation and committed
//! offsets, and one poll in each delivery mode. Committing after processing is at-least-once, committing before is
//! at-most-once, and at-least-once into a sink that dedupes by (partition, offset) is effectively-once.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::Rng;
use crate::topic::Topic;

/// How a group splits partitions among its members.
#[derive(Clone, Copy, Debug)]
pub enum Assignor {
    Range,
    RoundRobin,
}
/// Which partitions each member owns, by member id.
pub type Assignment = BTreeMap<u32, Vec<usize>>;

/// Split `parts` partitions among `members`: every partition gets exactly one owner.
pub fn assign(kind: Assignor, members: &BTreeSet<u32>, parts: usize) -> Assignment {
    let ms: Vec<u32> = members.iter().copied().collect();
    let mut out: Assignment = ms.iter().map(|&m| (m, vec![])).collect();
    if ms.is_empty() {
        return out;
    }
    match kind {
        // contiguous ranges: the first (parts % n) members get one extra partition
        Assignor::Range => {
            let (per, extra) = (parts / ms.len(), parts % ms.len());
            let mut next = 0;
            for (i, m) in ms.iter().enumerate() {
                let n = per + usize::from(i < extra);
                out.get_mut(m).unwrap().extend(next..next + n);
                next += n;
            }
        }
        Assignor::RoundRobin => {
            (0..parts).for_each(|p| out.get_mut(&ms[p % ms.len()]).unwrap().push(p))
        }
    }
    out
}

pub(crate) fn check_assignment(a: &Assignment, parts: usize) {
    let mut owners = vec![0; parts];
    a.values().flatten().for_each(|&p| owners[p] += 1);
    assert!(
        owners.iter().all(|&c| c == 1),
        "every partition owned by exactly one member: {a:?}"
    );
    let sizes: Vec<usize> = a.values().map(Vec::len).collect();
    assert!(
        sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1,
        "balanced within 1: {a:?}"
    );
}

pub(crate) struct Group {
    name: String,
    topic: String,
    assignor: Assignor,
    pub(crate) parts: usize,
    pub(crate) members: BTreeSet<u32>,
    pub(crate) generation: u32,
    pub(crate) assignment: Assignment,
    offsets: BTreeMap<(String, String, usize), u64>, // the __consumer_offsets analogue
}

impl Group {
    pub(crate) fn new(name: &str, topic: &str, assignor: Assignor, parts: usize) -> Self {
        let (name, topic) = (name.to_string(), topic.to_string());
        Group {
            name,
            topic,
            assignor,
            parts,
            members: BTreeSet::new(),
            generation: 0,
            assignment: BTreeMap::new(),
            offsets: BTreeMap::new(),
        }
    }
    /// eager rebalance: everyone gives up everything, then the whole assignment is recomputed
    fn rebalance(&mut self) {
        self.generation += 1;
        self.assignment = assign(self.assignor, &self.members, self.parts);
        if !self.members.is_empty() {
            check_assignment(&self.assignment, self.parts);
        }
    }
    pub(crate) fn join(&mut self, m: u32) {
        self.members.insert(m);
        self.rebalance();
    }
    pub(crate) fn leave(&mut self, m: u32) {
        self.members.remove(&m);
        self.rebalance();
    }
    pub(crate) fn committed(&self, p: usize) -> u64 {
        self.offsets
            .get(&(self.name.clone(), self.topic.clone(), p))
            .copied()
            .unwrap_or(0)
    }
    fn commit(&mut self, p: usize, next: u64) {
        let old = self.committed(p);
        assert!(
            next >= old,
            "committed offsets only move forward in this model"
        );
        self.offsets
            .insert((self.name.clone(), self.topic.clone(), p), next);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(clippy::enum_variant_names)] // the usual names of the three delivery guarantees
pub(crate) enum Mode {
    AtLeastOnce,
    AtMostOnce,
    EffectivelyOnce,
}

/// what the downstream system observed. With `dedupe`, applying (partition, offset) twice is a no-op.
pub(crate) struct Sink {
    dedupe: bool,
    pub(crate) delivered: Vec<Vec<u64>>, // every delivery, in arrival order
    applied: Vec<HashSet<u64>>,
    pub(crate) effects: Vec<Vec<u64>>, // deliveries that took effect
}

impl Sink {
    pub(crate) fn new(parts: usize, dedupe: bool) -> Self {
        Sink {
            dedupe,
            delivered: vec![vec![]; parts],
            applied: vec![HashSet::new(); parts],
            effects: vec![vec![]; parts],
        }
    }
    fn apply(&mut self, p: usize, offset: u64) {
        self.delivered[p].push(offset);
        if !self.dedupe || self.applied[p].insert(offset) {
            self.effects[p].push(offset);
        }
    }
}

/// one poll by `member`. Returns true if it crashed mid-way (the caller then removes it WITHOUT any commit).
pub(crate) fn poll(
    g: &mut Group,
    t: &Topic,
    sink: &mut Sink,
    member: u32,
    mode: Mode,
    rng: &mut Rng,
    crash_pct: u64,
) -> bool {
    for p in g.assignment[&member].clone() {
        let recs = t
            .fetch(p, g.committed(p), 5)
            .expect("no retention in this scenario");
        let Some(last) = recs.last() else { continue };
        let end = last.offset + 1;
        if mode == Mode::AtMostOnce {
            g.commit(p, end); // commit first...
            if rng.chance(crash_pct) {
                return true; // ...crash before processing: these records are skipped forever
            }
            recs.iter().for_each(|r| sink.apply(p, r.offset));
        } else {
            let crash_at = rng
                .chance(crash_pct)
                .then(|| rng.below(recs.len() as u64) as usize);
            for (i, r) in recs.iter().enumerate() {
                if crash_at == Some(i) {
                    return true; // processed i records, committed none: the new owner redelivers them
                }
                sink.apply(p, r.offset);
            }
            g.commit(p, end); // process first, then commit
        }
    }
    false
}
