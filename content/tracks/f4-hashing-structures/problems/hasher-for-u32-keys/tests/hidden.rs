use solution::*;

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};

#[allow(dead_code)]
fn hash(n: u32) -> u64 {
    BuildHasherDefault::<U32Hasher>::default().hash_one(n)
}

#[test]
fn zero_and_max_work() {
    let mut m: FastMap<u32> = FastMap::default();
    m.insert(0, 1);
    m.insert(u32::MAX, 2);
    check!(
        r#"keys 0 and u32::MAX"#,
        (m.get(&0), m.get(&u32::MAX)),
        (Some(&1), Some(&2))
    );
}

#[test]
fn powers_of_two_spread() {
    check!(
        r#"keys 1 << k for k in 0..32 are all different"#,
        (0..32)
            .map(|k| hash(1u32 << k))
            .collect::<HashSet<_>>()
            .len(),
        32
    );
}

#[test]
fn high_bit_keys_spread() {
    check!(
        r#"keys i << 16, i < 65536: distinct hash & 0xFFFF"#,
        (0..65_536u32)
            .map(|i| hash(i << 16) & 0xFFFF)
            .collect::<HashSet<_>>()
            .len()
            >= 40_000,
        true
    );
}

#[test]
fn multiples_of_a_million_spread() {
    check!(
        r#"keys 1_000_000 * i, i < 4000"#,
        (0..4000u32)
            .map(|i| hash(i * 1_000_000) & 0xFFF)
            .collect::<HashSet<_>>()
            .len()
            >= 2000,
        true
    );
}

#[test]
fn a_page_aligned_map_stays_fast() {
    let strided = |m: &mut FastMap<u32>| {
        (0..20_000u32).for_each(|i| {
            m.insert(i << 12, i);
        })
    };
    let plain = |m: &mut FastMap<u32>| {
        (0..20_000u32).for_each(|i| {
            m.insert(i, i);
        })
    };
    let fast = anneal_prelude::median_time(9, || plain(&mut FastMap::default()))
        .max(std::time::Duration::from_micros(50));
    let slow = anneal_prelude::median_time(9, || strided(&mut FastMap::default()));
    check!(
        r#"inserting 20,000 keys i << 12 takes under 4 times the time of keys i"#,
        slow < fast * 4,
        true
    );
}

#[test]
fn write_handles_other_types() {
    let mut m: HashMap<(u32, u32), u32, BuildHasherDefault<U32Hasher>> = HashMap::default();
    m.insert((1, 2), 5);
    m.insert((2, 1), 6);
    check!(
        r#"a (u32, u32) key through write()"#,
        m.get(&(1, 2)),
        Some(&5)
    );
}

#[test]
fn finish_does_not_change_the_state() {
    let mut h = U32Hasher::default();
    h.write_u32(9);
    check!(r#"finish twice"#, h.finish() == h.finish(), true);
}

#[test]
fn random_operations_match_the_std_map() {
    let mut rng = anneal_prelude::Rng::new(9101);
    for _ in 0..200 {
        let mut fast: FastMap<u32> = FastMap::default();
        let mut model: HashMap<u32, u32> = HashMap::new();
        let mut log = Vec::new();
        for _ in 0..rng.int(0, 40) {
            let k = *rng.pick(&[0u32, 1, 2, 4096, 8192, 1 << 20, u32::MAX, 7, 123_456]);
            let v = rng.int(0, 99) as u32;
            if rng.bool() {
                log.push(format!("insert({k}, {v})"));
                check!(log.join(", "), fast.insert(k, v), model.insert(k, v));
            } else {
                log.push(format!("remove({k})"));
                check!(log.join(", "), fast.remove(&k), model.remove(&k));
            }
            check!(
                format!("len after {}", log.join(", ")),
                (fast.len(), fast.get(&k).copied()),
                (model.len(), model.get(&k).copied())
            );
        }
    }
}
