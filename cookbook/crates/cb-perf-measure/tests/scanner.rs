//! The four scanners against each other and against exact allocation counts. This test binary installs the counting
//! allocator, which is why it is an integration test: a library cannot choose the program's global allocator.

use perf_measure::alloc::{CountingAlloc, measure};
use perf_measure::rng::Rng;
use perf_measure::scanner::{VARIANTS, generate, naive};

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

/// 2,000 random inputs, from empty to a few hundred lines, with the damage the contract names. Every variant must equal
/// the naive one, which is the simplest reading of the contract.
#[test]
fn every_variant_equals_the_naive_scanner_on_random_messy_input() {
    let mut rng = Rng(2026);
    for case in 0..2_000 {
        let lines = rng.below(60) as usize;
        let mut text = generate(lines, case, case % 3 != 0);
        // Damage the text: cut at a random byte on a char boundary (no trailing newline, a partial last line).
        if !text.is_empty() && rng.below(3) == 0 {
            let mut cut = rng.below(text.len() as u64) as usize;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
        }
        // Splice in non-ASCII text, which must never be treated as a separator or break a boundary.
        if rng.below(4) == 0 {
            text.push_str("2026 ERROR módulo-é 5ms ünïcode ✓\n2026 WARN \u{a0}x 5ms y\n");
        }
        let want = naive(&text);
        for (name, f) in VARIANTS {
            assert_eq!(f(&text), want, "{name} differs on case {case}: {text:?}");
        }
    }
}

/// Allocation counts are exact and machine-independent, so they are asserted as numbers, not as a direction.
#[test]
fn allocations_per_line_fall_with_each_version() {
    let text = generate(10_000, 5, false);
    let lines = 10_000;
    let counts: Vec<(&str, u64)> = VARIANTS.iter().map(|(n, f)| (*n, measure(|| f(&text)).1.allocs)).collect();
    println!("{counts:?}");
    let naive_allocs = counts[0].1;
    // naive: one String for the line, a Vec for the fields (grown a few times) and one String per field.
    assert!(naive_allocs > 8 * lines, "naive: {naive_allocs} allocations for {lines} lines");
    // After the fix, only the map (growing as modules appear) and the final report allocate: independent of line count.
    for (name, allocs) in &counts[1..] {
        assert!(*allocs < 100, "{name}: {allocs} allocations for {lines} lines");
    }
    // The count must not grow with input size for the fixed versions.
    let big = generate(40_000, 5, false);
    for (name, f) in &VARIANTS[1..] {
        let a = measure(|| f(&big)).1.allocs;
        assert!(a < 100, "{name}: {a} allocations for 40000 lines");
    }
}
