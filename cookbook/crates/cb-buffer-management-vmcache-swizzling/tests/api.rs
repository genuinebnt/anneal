//! The public API, used the way a reader would use it: put a tree behind a pool and read it, and latch vmcache pages.

use buffer_management_vmcache_swizzling::{
    HashPool, Pool, SwizzlePool, VmCache, build_tree, get, scan, update, verify_page,
};

#[test]
fn both_pools_answer_the_same_and_swizzling_skips_the_hash_table() {
    let mut pools: Vec<Box<dyn Pool>> = vec![];
    for swizzle in [false, true] {
        let (disk, root) = build_tree(10_000);
        pools.push(if swizzle {
            Box::new(SwizzlePool::new(disk, root, 40, 0.1))
        } else {
            Box::new(HashPool::new(disk, root, 40))
        });
    }
    for p in &mut pools {
        for k in 0..2000 {
            assert_eq!(get(p.as_mut(), k * 2), Some(k * 10));
        }
        assert!(update(p.as_mut(), 4, 1));
        assert_eq!(scan(p.as_mut(), 3, 2), vec![(4, 1), (6, 30)]);
        p.flush();
    }
    let (h, s) = (pools[0].stats(), pools[1].stats());
    assert_eq!(h.node_accesses, s.node_accesses);
    assert!(s.hash_lookups < h.hash_lookups / 2);
}

#[test]
fn a_shared_latch_pins_a_page_under_pressure() {
    let vm = VmCache::new(16, 4);
    vm.increment(3);
    vm.lock_shared(3);
    for p in (0..16).filter(|&p| p != 3).cycle().take(200) {
        vm.increment(p);
    }
    assert!(vm.resident_pages().contains(&3));
    vm.unlock_shared(3);
    assert_eq!(verify_page(3, &vm.optimistic_read(3)), 1);
}

#[test]
fn a_write_in_the_middle_of_an_optimistic_read_invalidates_it() {
    let vm = VmCache::new(4, 4);
    assert!(
        vm.try_optimistic(0, || {}).is_none(),
        "an evicted page must be faulted in first"
    );
    vm.optimistic_read(0);
    assert!(vm.try_optimistic(0, || vm.increment(0)).is_none());
    assert!(vm.try_optimistic(0, || {}).is_some());
}
