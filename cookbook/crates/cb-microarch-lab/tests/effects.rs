//! Each effect the lab teaches, asserted as a direction with a wide margin. Exact cycles belong to one core; these say only
//! that the effect exists. A failure on a new machine is a finding about that machine, not necessarily a bug.

use microarch_lab::branches::*;
use microarch_lab::chains::*;
use microarch_lab::memory::*;
use microarch_lab::ns_per;
use std::hint::black_box;

#[test]
fn one_float_accumulator_is_much_slower_than_eight() {
    let v: Vec<f64> = (0..16_384).map(|i| 1.0 / (1.0 + i as f64)).collect();
    let one = ns_per(1.0, || sum_f64::<1>(black_box(&v)));
    let eight = ns_per(1.0, || sum_f64::<8>(black_box(&v)));
    assert!(one > 2.0 * eight, "one {one} ns, eight {eight} ns");
}

#[test]
fn two_narrow_stores_defeat_forwarding() {
    let mut slot = 0u64;
    let same = ns_per(1.0, || forward_same(&mut slot, 10_000));
    let split = ns_per(1.0, || forward_split(&mut slot, 10_000));
    assert!(split > 4.0 * same, "same {same} ns, split {split} ns");
}

#[test]
fn a_load_that_crosses_a_line_is_slower() {
    let l = Lines::default();
    let inside = ns_per(1.0, || load_chain(&l, 8, 10_000));
    let across = ns_per(1.0, || load_chain(&l, 60, 10_000));
    assert!(across > 1.3 * inside, "inside {inside} ns, across {across} ns");
}

#[test]
fn random_branches_cost_far_more_than_a_short_pattern() {
    let n = 1 << 16;
    let short = pattern(8, n, 1);
    let random = pattern(n, n, 1);
    let a = ns_per(1.0, || count_branchy(black_box(&short)));
    let b = ns_per(1.0, || count_branchy(black_box(&random)));
    let c = ns_per(1.0, || count_branchless(black_box(&random)));
    assert!(b > 3.0 * a, "short {a} ns, random {b} ns");
    assert!(c < b / 3.0, "branchless {c} ns, branchy random {b} ns");
}
