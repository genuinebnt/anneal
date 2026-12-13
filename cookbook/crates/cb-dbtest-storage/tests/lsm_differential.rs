//! Shape 4: differential testing. Three compaction policies must be indistinguishable to a reader: they may differ in cost,
//! never in answers. Compared with each other and with a map.
use dbtest_kit::Rng;
use lsm_compaction_strategies::{Policy, Tree};
use std::collections::BTreeSet;

#[test]
fn every_policy_answers_like_a_set() {
    for seed in 0..25u64 {
        let policies = [Policy::Leveled, Policy::SizeTiered, Policy::Lazy];
        let mut trees: Vec<Tree> = policies.iter().map(|p| Tree::new(*p)).collect();
        let mut model = BTreeSet::new();
        let mut r = Rng::new(seed);
        for step in 0..3000 {
            let key = r.skewed(400);
            if r.chance(70) {
                trees.iter_mut().for_each(|t| t.put(key));
                model.insert(key);
            } else {
                trees.iter_mut().for_each(|t| t.delete(key));
                model.remove(&key);
            }
            if step % 97 == 0 {
                let probe = r.below(450);
                for (i, t) in trees.iter_mut().enumerate() {
                    assert_eq!(t.get(probe).is_some(), model.contains(&probe), "seed {seed} step {step} policy {:?}: get({probe})", policies[i]);
                }
            }
        }
        let (lo, hi) = (50, 300);
        let want: Vec<u64> = model.range(lo..=hi).copied().collect();
        for (i, t) in trees.iter_mut().enumerate() {
            let got: Vec<u64> = t.scan(lo, hi, false).into_iter().map(|(k, _)| k).collect();
            assert_eq!(got, want, "seed {seed} policy {:?}: scan", policies[i]);
        }
    }
}

#[test]
fn compaction_drops_tombstones_but_never_resurrects_a_key() {
    // the classic LSM bug: a tombstone dropped too early lets an older value show again
    let mut t = Tree::new(Policy::Leveled);
    for k in 0..2000u64 {
        t.put(k);
    }
    for k in (0..2000u64).step_by(2) {
        t.delete(k);
    }
    for k in 2000..6000u64 {
        t.put(k); // pushes everything through compactions
    }
    for k in 0..2000u64 {
        assert_eq!(t.get(k).is_some(), k % 2 == 1, "key {k} resurrected or lost");
    }
}
