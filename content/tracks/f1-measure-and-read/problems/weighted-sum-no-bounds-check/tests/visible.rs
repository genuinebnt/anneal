use solution::*;

use std::panic::{catch_unwind, AssertUnwindSafe};

/// What the function is for, written the plain way.
#[allow(dead_code)]
fn reference(values: &[u32], weights: &[u32]) -> u64 {
    values
        .iter()
        .zip(weights)
        .map(|(&v, &w)| v as u64 * w as u64)
        .sum()
}

#[test]
fn equal_lengths() {
    check!(
        r#"values [1, 2, 3], weights [10, 20, 30]"#,
        weighted_sum(&[1, 2, 3], &[10, 20, 30]),
        140
    );
}

#[test]
fn empty() {
    check!(r#"no values"#, weighted_sum(&[], &[7, 7]), 0);
}

#[test]
fn extra_weights_are_ignored() {
    check!(
        r#"values [1, 2], weights [5, 5, 5]"#,
        weighted_sum(&[1, 2], &[5, 5, 5]),
        15
    );
}

#[test]
fn products_are_computed_in_64_bits() {
    check!(
        r#"u32::MAX * 2"#,
        weighted_sum(&[u32::MAX], &[2]),
        8_589_934_590
    );
}

#[test]
fn short_weights_panic() {
    let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[1, 2], &[5])));
    check!("values [1, 2], weights [5] panics", r.is_err(), true);
}

#[test]
fn the_loop_has_no_bounds_check() {
    let body = anneal_prelude::asm::function("weighted_sum");
    check!(
        "`weighted_sum` calls panic_bounds_check",
        anneal_prelude::asm::calls(&body, "panic_bounds_check"),
        false
    );
}
