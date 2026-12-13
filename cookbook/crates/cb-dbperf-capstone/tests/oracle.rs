use dbperf_capstone::*;
use dbperf_workbench::data::*;
use dbperf_workbench::query::*;
use perf_measure::rng::Rng;

fn tables(norders: usize, ncust: usize) -> (Orders, Customers) {
    let c = customers(ncust);
    let o = orders(norders, &c);
    (o, c)
}

#[test]
fn every_step_equals_the_oracle_on_the_workbench_data_and_on_edge_ranges() {
    let (o, c) = tables(60_000, 3000);
    for (lo, hi) in [(1000, 1900), (0, DAYS), (0, 0), (500, 500), (900, 100), (DAYS - 1, DAYS), (0, 1), (5000, 6000)] {
        let want = oracle(&o, &c, lo, hi);
        assert_eq!(e3_direct_join(&o, &c, lo, hi), want, "e3 {lo}..{hi}");
        assert_eq!(e4_predicated(&o, &c, lo, hi), want, "e4 {lo}..{hi}");
        assert_eq!(e4b_branchy(&o, &c, lo, hi), want, "e4b {lo}..{hi}");
        for threads in [1usize, 2, 3, 8] {
            for morsel in [1usize, 7, 4096, 1_000_000] {
                assert_eq!(e5_parallel(&o, &c, lo, hi, threads, morsel), want, "e5 {lo}..{hi} threads {threads} morsel {morsel}");
            }
        }
    }
}

#[test]
fn empty_and_tiny_inputs() {
    for (no, nc) in [(0usize, 0usize), (0, 5), (1, 1), (3, 1)] {
        let c = customers(nc);
        let o = orders(no, &c);
        let want = oracle(&o, &c, 0, DAYS);
        assert_eq!(e3_direct_join(&o, &c, 0, DAYS), want);
        assert_eq!(e4_predicated(&o, &c, 0, DAYS), want);
        assert_eq!(e5_parallel(&o, &c, 0, DAYS, 4, 3), want);
    }
}

#[test]
fn the_direct_array_is_used_only_when_ids_are_bounded_and_both_paths_agree() {
    let dense: Vec<(u32, u8)> = (0..1000u32).map(|i| (i * 3 + 11, (i % 16) as u8)).collect();
    assert!(RegionMap::build(&dense).is_direct());
    let sparse: Vec<(u32, u8)> = (0..1000u32).map(|i| (i.wrapping_mul(2_654_435_761) | 1, (i % 16) as u8)).collect();
    let sp = RegionMap::build(&sparse);
    assert!(!sp.is_direct(), "ids up to 2^32 must not allocate a 4 GiB array");
    // a table with sparse ids goes through the hash path and still equals the oracle
    let mut rng = Rng(5);
    let c = Customers { rows: sparse.clone() };
    let mut o = orders(0, &c);
    for _ in 0..20_000 {
        let cust = if rng.below(10) == 0 { 2 } else { sparse[rng.below(1000) as usize].0 };
        let (day, qty, price) = (rng.below(DAYS as u64) as u32, 1 + rng.below(20) as u32, 1 + rng.below(1000) as u32);
        o.cust.push(cust);
        o.day.push(day);
        o.qty.push(qty);
        o.price.push(price);
    }
    let want = oracle(&o, &c, 100, 3000);
    assert_eq!(e3_direct_join(&o, &c, 100, 3000), want);
    assert_eq!(e4_predicated(&o, &c, 100, 3000), want);
    assert_eq!(e5_parallel(&o, &c, 100, 3000, 4, 1000), want);
    // customer ids past the end of a direct array are orphans, not a panic
    let d = RegionMap::build(&dense);
    assert_eq!(d.region(4_000_000_000), 16);
    assert_eq!(d.region(0), 16);
}
