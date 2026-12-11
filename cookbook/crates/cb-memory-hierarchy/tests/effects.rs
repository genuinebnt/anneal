//! Each effect the lab teaches, asserted as a direction with a wide margin. Exact latencies belong to one machine; these
//! say only that the effect exists. A failure on a new machine is a finding about that machine.

use memory_hierarchy::chase::Ring;
use memory_hierarchy::icache::call_cycle;
use memory_hierarchy::sorted::*;
use memory_hierarchy::stride::{array, sum_stride};
use memory_hierarchy::{ns_per, sharing};
use std::hint::black_box;

/// Timing tests must not share the machine: a thread of another test would be noise for this one.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn chase_ns(bytes: usize) -> f64 {
    let ring = Ring::new(bytes, 1);
    let steps = 1 << 19;
    ns_per(steps as f64, || ring.walk(black_box(steps)))
}

#[test]
fn latency_climbs_the_ladder_from_l1_to_dram() {
    let _g = serial();
    let l1 = chase_ns(16 << 10);
    let l2 = chase_ns(256 << 10);
    let dram = chase_ns(256 << 20);
    assert!(l2 > 2.0 * l1, "L1 {l1} ns, L2 {l2} ns");
    assert!(dram > 10.0 * l1, "L1 {l1} ns, DRAM {dram} ns");
    assert!(dram > 4.0 * l2, "L2 {l2} ns, DRAM {dram} ns");
}

#[test]
fn a_stride_of_one_line_costs_far_more_per_read_than_a_stride_of_one() {
    let _g = serial();
    let v = array();
    let one = ns_per((1 << 21) as f64, || sum_stride(black_box(&v), 1, 1 << 21));
    let line = ns_per((1 << 21) as f64, || sum_stride(black_box(&v), 16, 1 << 21));
    assert!(line > 4.0 * one, "stride 1 {one} ns, stride 16 {line} ns");
}

#[cfg(unix)]
mod unix {
    use memory_hierarchy::pages::*;
    use memory_hierarchy::ns_per;

    #[test]
    fn the_first_touch_of_a_page_costs_far_more_than_the_second() {
        let _g = super::serial();
        let t = touch_twice(20_000).unwrap();
        assert!(t.first_ns_per_page > 10.0 * t.second_ns_per_page, "{t:?}");
    }

    #[test]
    fn huge_pages_remove_the_translation_cost_when_the_kernel_grants_them() {
        let _g = super::serial();
        let mut plain = PageRing::new(16_384, false, 1).unwrap();
        let mut huge = PageRing::new(16_384, true, 1).unwrap();
        if huge.huge_bytes() < 32 << 20 {
            eprintln!("skipped: the kernel did not back the mapping with huge pages");
            return;
        }
        let a = ns_per(1e5, || plain.walk(100_000));
        let b = ns_per(1e5, || huge.walk(100_000));
        assert!(a > 1.5 * b, "4 KiB pages {a} ns, huge pages {b} ns");
    }
}

#[test]
fn a_footprint_larger_than_the_instruction_cache_slows_the_same_work() {
    let _g = serial();
    let one = ns_per(1e5, || call_cycle(1, 100_000, black_box(1)));
    let many = ns_per(1e5, || call_cycle(1024, 100_000, black_box(1)));
    assert!(many > 1.5 * one, "1 function {one} ns, 1024 functions {many} ns");
}

#[test]
fn counters_on_one_line_slow_every_thread_that_shares_it() {
    let _g = serial();
    let cpus = perf_measure::env::logical_cpus();
    if cpus < 4 {
        eprintln!("skipped: needs 4 cpus, found {cpus}");
        return;
    }
    let (packed, _) = sharing::ns_packed(4, 2_000_000);
    let (padded, _) = sharing::ns_padded(4, 2_000_000);
    assert!(packed > 4.0 * padded, "same line {packed} ns, own line {padded} ns");
}

#[test]
fn sorted_data_makes_the_branch_cheap_and_random_data_does_not() {
    let _g = serial();
    let d = data(1 << 15, 1);
    let mut s = d.clone();
    s.sort_unstable();
    let random = ns_per(1.0, || sum_big_branchy(black_box(&d)));
    let sorted = ns_per(1.0, || sum_big_branchy(black_box(&s)));
    let flat = ns_per(1.0, || sum_big_branchless(black_box(&d)));
    assert!(random > 3.0 * sorted, "random {random} ns, sorted {sorted} ns");
    assert!(flat < random / 3.0, "branchless {flat} ns, branchy {random} ns");
}
