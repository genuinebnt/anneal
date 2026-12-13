//! The effects the lab teaches. Allocation counts are asserted exactly, since they do not vary; times as directions with
//! wide margins, since they belong to one machine.

use layout_zero_copy::cast::*;
use layout_zero_copy::records::*;
use layout_zero_copy::smallstr::SmallStr;
use layout_zero_copy::soa::*;
use layout_zero_copy::utf8::*;
use layout_zero_copy::ns_per;
use perf_measure::alloc::{measure, CountingAlloc};
use std::hint::black_box;

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn the_borrowing_parsers_allocate_nothing_and_the_owning_one_allocates_per_field() {
    let _g = serial();
    let text = lines(1000, 1);
    let (a, owned) = measure(|| run_owned(&text));
    let (b, borrowed) = measure(|| run_borrowed(&text));
    let (c, bytes) = measure(|| run_bytes(text.as_bytes()));
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(borrowed.allocs, 0);
    assert_eq!(bytes.allocs, 0);
    assert!(owned.allocs >= 6 * 1000, "owning parser: {} allocations for 1000 lines", owned.allocs);
}

#[test]
fn the_owning_parser_is_much_slower_than_the_borrowing_one() {
    let _g = serial();
    let text = lines(20_000, 1);
    let owned = ns_per(1.0, || run_owned(black_box(&text)));
    let borrowed = ns_per(1.0, || run_borrowed(black_box(&text)));
    assert!(owned > 1.8 * borrowed, "owning {owned} ns, borrowing {borrowed} ns");
}

#[test]
fn short_strings_inline_allocate_nothing_for_the_strings_themselves() {
    let _g = serial();
    let ids: Vec<String> = (0..10_000u32).map(|i| format!("user-{i}")).collect();
    let (_, strings) = measure(|| ids.to_vec());
    let (_, small) = measure(|| ids.iter().map(|s| SmallStr::new(s)).collect::<Vec<_>>());
    assert!(strings.allocs >= 10_000);
    assert_eq!(small.allocs, 1, "only the vector's own buffer");
}

#[test]
fn splitting_hot_from_cold_speeds_a_large_scan() {
    let _g = serial();
    let b = make(1 << 21, 1);
    let aos = ns_per(1.0, || value_aos(black_box(&b.aos), 5000));
    let soa = ns_per(1.0, || value_soa(black_box(&b.prices), black_box(&b.qtys), 5000));
    assert!(aos > 3.0 * soa, "AoS {aos} ns, SoA {soa} ns");
}

#[test]
fn a_cast_in_place_beats_copying_the_records_out() {
    let _g = serial();
    let recs: Vec<Wire> = (0..500_000).map(|i| Wire { ts: i, price: (i % 1000) as u32, qty: 7 }).collect();
    let file = AlignedBytes::from_bytes(&encode_wire(&recs));
    let total = |v: &[Wire]| v.iter().map(|w| w.price as u64 * w.qty as u64).sum::<u64>();
    let (_, c) = measure(|| total(try_cast_slice::<Wire>(file.as_bytes()).unwrap()));
    assert_eq!(c.allocs, 0);
    let cast = ns_per(1.0, || total(try_cast_slice::<Wire>(black_box(file.as_bytes())).unwrap()));
    let copy = ns_per(1.0, || total(&read_unaligned_all::<Wire>(black_box(file.as_bytes())).unwrap()));
    assert!(copy > 1.5 * cast, "cast {cast} ns, copy {copy} ns");
}

#[test]
fn the_standard_validator_is_far_faster_than_a_byte_loop_on_ascii() {
    let _g = serial();
    let a = ascii_text(1 << 20, 1);
    let naive = ns_per(1.0, || validate_naive(black_box(&a)));
    let std = ns_per(1.0, || std_check(black_box(&a)));
    assert!(naive > 10.0 * std, "naive {naive} ns, std {std} ns");
}
