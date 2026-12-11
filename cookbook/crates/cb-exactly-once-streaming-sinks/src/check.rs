//! What a sink should show, and a checker for it.
use crate::engine::{Out, Record};
use crate::Rng;
use std::collections::{BTreeMap, BTreeSet};

/// Generate `partitions` input logs of `per_partition` records over `keys` keys. Values are positive, so a key's running sum strictly grows.
pub fn make_input(partitions: usize, per_partition: usize, keys: u32, seed: u64) -> Vec<Vec<Record>> {
    let mut r = Rng(seed ^ 0xABCD);
    (0..partitions)
        .map(|p| (0..per_partition).map(|off| Record { p, off, key: (r.next_u64() % keys as u64) as u32, val: 1 + (r.next_u64() % 9) as i64 }).collect())
        .collect()
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Report {
    /// inputs with no output at all
    pub missing: usize,
    /// outputs beyond the first for the same input
    pub duplicates: usize,
    /// keys whose outputs are not the running sums of any single order of their inputs
    pub inconsistent_keys: usize,
}

impl Report {
    pub fn exactly_once(&self) -> bool {
        self.missing == 0 && self.duplicates == 0 && self.inconsistent_keys == 0
    }
}

/// Judge the visible outputs against the inputs.
///
/// Exactly-once means: each input appears once, and the outputs of each key are what *some* failure-free run could have produced. The
/// operator merges partitions in a timing-dependent order, so there is no single expected stream; but for any order, sorting a key's
/// outputs by running sum must give consecutive differences equal to the inputs' own values, each input used once.
pub fn judge(input: &[Vec<Record>], visible: &[Out]) -> Report {
    let all: BTreeMap<(usize, usize), &Record> = input.iter().flatten().map(|r| ((r.p, r.off), r)).collect();
    let mut count: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut last: BTreeMap<(usize, usize), &Out> = BTreeMap::new();
    for o in visible {
        *count.entry(o.id).or_insert(0) += 1;
        last.insert(o.id, o);
    }
    let missing = all.keys().filter(|id| !count.contains_key(id)).count();
    let duplicates = count.values().map(|c| c - 1).sum();
    let mut keys: BTreeSet<u32> = BTreeSet::new();
    keys.extend(all.values().map(|r| r.key));
    let mut inconsistent = 0;
    for k in keys {
        let mut outs: Vec<&&Out> = last.values().filter(|o| o.key == k).collect();
        outs.sort_by_key(|o| o.sum);
        let mut prev = 0;
        let mut ok = true;
        for o in outs {
            ok &= all.get(&o.id).is_some_and(|r| r.key == k && o.sum - prev == r.val);
            prev = o.sum;
        }
        // the last sum must be the total only when nothing is missing for this key
        let total: i64 = all.values().filter(|r| r.key == k).map(|r| r.val).sum();
        let present_all = all.iter().filter(|(_, r)| r.key == k).all(|(id, _)| count.contains_key(id));
        if present_all {
            ok &= prev == total;
        }
        if !ok {
            inconsistent += 1;
        }
    }
    Report { missing, duplicates, inconsistent_keys: inconsistent }
}
