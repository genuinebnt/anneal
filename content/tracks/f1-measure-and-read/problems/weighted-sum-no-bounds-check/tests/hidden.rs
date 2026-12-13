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
fn no_weights_at_all_with_no_values() {
    check!(r#"both empty"#, weighted_sum(&[], &[]), 0);
}

#[test]
fn one_value_one_weight() {
    check!(r#"[6], [7]"#, weighted_sum(&[6], &[7]), 42);
}

#[test]
fn zero_weights_give_zero() {
    check!(
        r#"[9, 9, 9], [0, 0, 0]"#,
        weighted_sum(&[9, 9, 9], &[0, 0, 0]),
        0
    );
}

#[test]
fn the_largest_product_fits() {
    check!(
        r#"u32::MAX * u32::MAX"#,
        weighted_sum(&[u32::MAX], &[u32::MAX]),
        18_446_744_065_119_617_025
    );
}

#[test]
fn each_weight_goes_with_its_own_value() {
    check!(
        r#"[1, 0, 0], [5, 100, 100]"#,
        weighted_sum(&[1, 0, 0], &[5, 100, 100]),
        5
    );
}

#[test]
fn no_weights_for_some_values_panics() {
    let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[1], &[])));
    check!("values [1], weights [] panics", r.is_err(), true);
}

#[test]
fn one_weight_short_panics_even_when_the_sum_would_not_need_it() {
    // The last value is zero, so a version that stops early would still get the right number. It must panic.
    let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[3, 4, 0], &[1, 1])));
    check!("values [3, 4, 0], weights [1, 1] panics", r.is_err(), true);
}

#[test]
fn a_long_input() {
    let values: Vec<u32> = (0..1_000_000u32).collect();
    let weights = vec![3u32; 1_000_000];
    check!(
        "a million values, every weight 3",
        weighted_sum(&values, &weights),
        3 * (999_999u64 * 1_000_000 / 2)
    );
}

#[test]
fn random_slices_match_the_reference() {
    let mut rng = anneal_prelude::Rng::new(4471);
    for _ in 0..300 {
        let n = rng.below(40);
        let extra = rng.below(4);
        let values: Vec<u32> = rng
            .vec::<i64>(n, 0, u32::MAX as i64)
            .into_iter()
            .map(|x| x as u32)
            .collect();
        let weights: Vec<u32> = rng
            .vec::<i64>(n + extra, 0, 1000)
            .into_iter()
            .map(|x| x as u32)
            .collect();
        check!(
            format!("values {:?}, weights {:?}", values, weights),
            weighted_sum(&values, &weights),
            reference(&values, &weights)
        );
    }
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
