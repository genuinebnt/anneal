//! Shape 7: one test, two implementations. Extendible and linear hashing share a trait, so a single generic model test
//! drives both and a failure names the one that broke. Adversarial keys: all multiples of a power of two share their low
//! hash bits' structure only if the hash is weak, so the test also uses sequential and strided keys.
use dbtest_kit::Rng;
use hash_and_bitmap_indexes::{DynHash, Extendible, Linear};
use std::collections::HashMap;

fn model_test<H: DynHash>(mut h: H, name: &str, seed: u64, key_of: impl Fn(u64) -> u64) {
    let mut model: HashMap<u64, u64> = HashMap::new();
    let mut r = Rng::new(seed);
    for step in 0..4000u64 {
        let k = key_of(r.skewed(600));
        match r.below(10) {
            0..=5 => assert_eq!(h.insert(k, step), model.insert(k, step), "{name} seed {seed} step {step}: insert({k})"),
            6..=7 => assert_eq!(h.remove(k), model.remove(&k), "{name} seed {seed} step {step}: remove({k})"),
            _ => assert_eq!(h.get(k), model.get(&k).copied(), "{name} seed {seed} step {step}: get({k})"),
        }
        assert_eq!(h.len(), model.len(), "{name} seed {seed} step {step}: len");
        if step % 50 == 0 {
            h.check(); // the structural invariants of the directory or the split pointer
        }
    }
    for (k, v) in &model {
        assert_eq!(h.get(*k), Some(*v), "{name}: lost key {k}");
    }
}

#[test]
fn both_dynamic_hash_indexes_match_a_hashmap_on_awkward_key_sets() {
    let key_sets: [(&str, fn(u64) -> u64); 3] = [("dense", |k| k), ("stride 1024", |k| k * 1024), ("high bits only", |k| k << 40)];
    for seed in 0..6 {
        for (kn, f) in key_sets {
            model_test(Extendible::new(4), &format!("extendible/{kn}"), seed, f);
            model_test(Linear::new(4), &format!("linear/{kn}"), seed, f);
        }
    }
}
