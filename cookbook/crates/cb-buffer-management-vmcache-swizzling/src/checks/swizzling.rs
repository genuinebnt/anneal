//! Checks for Part A: tiny pools with the invariants checked after every operation, then the comparison table of
//! page-table lookups against swizzling at four memory sizes.

use std::hint::black_box;
use std::time::Instant;

use crate::Rng;
use crate::checks::workload::{check_disk, initial_oracle, tree_workload};
use crate::swizzling::hash_pool::HashPool;
use crate::swizzling::node::build_tree;
use crate::swizzling::swizzle_pool::SwizzlePool;
use crate::swizzling::tree::{Pool, get};

pub fn check_swizzling_correctness() -> Vec<String> {
    let mut report = Vec::new();
    // tiny pools force constant eviction; invariants are checked after EVERY operation
    for seed in 1..=40 {
        let mut rng = Rng::new(seed ^ 0xABC);
        let n = 600 + rng.below(3000);
        let capacity = 8 + rng.below(40) as usize;
        let cool = [0.05, 0.2, 0.6][rng.below(3) as usize];
        let (disk, root) = build_tree(n);
        let mut sp = SwizzlePool::new(disk, root, capacity, cool);
        let mut oracle = initial_oracle(n);
        let mut rng_ops = Rng::new(seed);
        for _ in 0..400 {
            tree_workload(&mut sp, &mut oracle, n, 1, rng_ops.next(), |_, _| {});
            sp.check_invariants();
        }
        sp.flush();
        sp.check_invariants();
        check_disk(sp.disk(), root, &oracle);
    }
    report.push("A: 40 x 400 operations on tiny pools: results == BTreeMap, swizzling invariants hold after every operation, flushed disk == oracle".to_string());
    report
}

pub fn check_swizzling_comparison() -> Vec<String> {
    let mut report = Vec::new();
    const N: u64 = 200_000;
    const OPS: u64 = 200_000;
    let total = build_tree(N).0.pages.len();
    report.push(format!(
        "\nA: page-table lookups vs swizzling, {N} keys in {total} pages, {OPS} skewed ops (90% on 10% of keys, 2% range scans)"
    ));
    report.push(
        "   memory   pool       lookups/node access   misses   evictions   rescues   disk writes"
            .to_string(),
    );
    for percent in [5usize, 20, 50, 110] {
        let capacity = total * percent / 100;
        let mut rows = vec![];
        for swizzle in [false, true] {
            let (disk, root) = build_tree(N);
            let mut oracle = initial_oracle(N);
            let mut pool: Box<dyn Pool> = if swizzle {
                Box::new(SwizzlePool::new(disk, root, capacity, 0.1))
            } else {
                Box::new(HashPool::new(disk, root, capacity))
            };
            tree_workload(pool.as_mut(), &mut oracle, N, OPS, 99, |_, _| {});
            pool.flush();
            check_disk(pool.disk(), root, &oracle);
            let s = pool.stats();
            let name = if swizzle { "swizzle" } else { "hash+clock" };
            report.push(format!(
                "   {percent:>4}%    {name:<10} {:>19.3} {:>8} {:>11} {:>9} {:>13}",
                s.hash_lookups as f64 / s.node_accesses as f64,
                s.misses,
                s.evictions,
                s.rescues,
                pool.disk().writes
            ));
            rows.push(s);
        }
        let (h, s) = (rows[0], rows[1]);
        assert_eq!(h.node_accesses, s.node_accesses, "same logical traversals");
        assert_eq!(h.hash_lookups, h.node_accesses);
        assert!(
            s.hash_lookups < h.hash_lookups / 2,
            "most traversals must stay on swizzled swips"
        );
        assert!(
            s.misses < h.misses * 3 / 2 + 100,
            "random cooling + FIFO must stay close to CLOCK"
        );
        if percent == 110 {
            assert_eq!(s.evictions, 0);
            assert_eq!(
                s.hash_lookups,
                s.misses - 1,
                "fully cached: only first touches take the slow path (the root has no lookup)"
            );
        }
    }
    // wall clock, fully cached, point reads only (printed, never asserted)
    let (d1, r1) = build_tree(N);
    let (d2, r2) = build_tree(N);
    let mut pools: [(&str, Box<dyn Pool>); 2] = [
        ("hash+clock", Box::new(HashPool::new(d1, r1, total + 8))),
        (
            "swizzle",
            Box::new(SwizzlePool::new(d2, r2, total + 8, 0.1)),
        ),
    ];
    for (name, p) in &mut pools {
        for k in 0..N {
            black_box(get(p.as_mut(), k * 2)); // warm up
        }
        let mut rng = Rng::new(3);
        let t = Instant::now();
        for _ in 0..1_000_000 {
            black_box(get(p.as_mut(), rng.below(N) * 2));
        }
        report.push(format!(
            "   fully cached point lookups, {name:<10}: {:.0} ns/op (timing, informational; std HashMap uses SipHash)",
            t.elapsed().as_nanos() as f64 / 1e6
        ));
    }
    report
}
