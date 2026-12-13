use solution::*;

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};

#[allow(dead_code)]
fn hash(n: u32) -> u64 {
    BuildHasherDefault::<U32Hasher>::default().hash_one(n)
}

#[test]
fn it_is_a_map() {
    let mut m: FastMap<&str> = FastMap::default();
    m.insert(1, "a");
    m.insert(2, "b");
    check!(
        r#"insert 1, 2; get both"#,
        (m.get(&1), m.get(&2), m.get(&3), m.len()),
        (Some(&"a"), Some(&"b"), None, 2)
    );
}

#[test]
fn equal_keys_hash_equal() {
    check!(r#"hash(42) twice"#, hash(42) == hash(42), true);
}

#[test]
fn small_keys_do_not_collide() {
    check!(
        r#"keys 0..100000"#,
        (0..100_000u32).map(hash).collect::<HashSet<_>>().len(),
        100_000
    );
}

#[test]
fn strided_keys_spread_over_the_low_bits() {
    check!(
        r#"keys i << 12, i < 20000: distinct hash & 0xFFFF"#,
        (0..20_000u32)
            .map(|i| hash(i << 12) & 0xFFFF)
            .collect::<HashSet<_>>()
            .len()
            >= 14_000,
        true
    );
}

#[test]
fn strided_keys_spread_over_the_tags() {
    check!(
        r#"keys i << 12: distinct hash >> 57"#,
        (0..20_000u32)
            .map(|i| hash(i << 12) >> 57)
            .collect::<HashSet<_>>()
            .len()
            >= 120,
        true
    );
}

#[test]
fn faster_than_siphash_on_random_keys() {
    let mut rng = anneal_prelude::Rng::new(9100);
    let keys: Vec<u32> = (0..200_000)
        .map(|_| rng.int(0, u32::MAX as i64) as u32)
        .collect();
    let run_std = || {
        let mut m: HashMap<u32, u32> = HashMap::with_capacity(keys.len());
        for &k in &keys {
            m.insert(k, k);
        }
        keys.iter().filter(|k| m.contains_key(k)).count()
    };
    let run_fast = || {
        let mut m: FastMap<u32> = FastMap::with_capacity_and_hasher(keys.len(), Default::default());
        for &k in &keys {
            m.insert(k, k);
        }
        keys.iter().filter(|k| m.contains_key(k)).count()
    };
    check!("same answer", run_fast(), run_std());
    anneal_prelude::assert_faster(
        "200k inserts and 200k lookups of random u32",
        1.5,
        7,
        run_std,
        run_fast,
    );
}
