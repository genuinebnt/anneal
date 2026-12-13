use solution::*;

#[test]
fn a_small_sum() {
    check!(r#"[1, 2, 3]"#, checked_total(&[1, 2, 3]), Ok(6));
}

#[test]
fn empty() {
    check!(r#"no numbers"#, checked_total(&[]), Ok(0));
}

#[test]
fn the_largest_sum_that_fits() {
    check!(r#"[u32::MAX]"#, checked_total(&[u32::MAX]), Ok(u32::MAX));
}

#[test]
fn overflow_names_the_index() {
    check!(
        r#"[u32::MAX, 1]"#,
        checked_total(&[u32::MAX, 1]),
        Err("overflow at index 1".to_string())
    );
}

#[test]
fn the_first_overflow_wins() {
    check!(
        r#"[u32::MAX, 1, 1]"#,
        checked_total(&[u32::MAX, 1, 1]),
        Err("overflow at index 1".to_string())
    );
}

#[test]
fn the_hot_function_does_not_build_the_message() {
    let body = anneal_prelude::asm::function("checked_total");
    check!(
        "`checked_total` calls a formatting function",
        anneal_prelude::asm::calls(&body, "format"),
        false
    );
    check!(
        "`checked_total` calls an allocator",
        anneal_prelude::asm::calls(&body, "alloc"),
        false
    );
}
