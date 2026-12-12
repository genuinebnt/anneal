use solution::*;

#[test]
fn a_zero_never_overflows() {
    check!(
        r#"[u32::MAX, 0, 0]"#,
        checked_total(&[u32::MAX, 0, 0]),
        Ok(u32::MAX)
    );
}

#[test]
fn overflow_at_index_zero_is_impossible() {
    check!(r#"[0, 0, 0]"#, checked_total(&[0, 0, 0]), Ok(0));
}

#[test]
fn index_in_the_middle() {
    check!(
        r#"[1, 2, 3, u32::MAX, 5]"#,
        checked_total(&[1, 2, 3, u32::MAX, 5]),
        Err("overflow at index 3".to_string())
    );
}

#[test]
fn two_halves_that_just_fit() {
    check!(
        r#"[u32::MAX / 2, u32::MAX / 2, 1]"#,
        checked_total(&[u32::MAX / 2, u32::MAX / 2, 1]),
        Ok(u32::MAX)
    );
}

#[test]
fn two_halves_that_just_do_not() {
    check!(
        r#"[u32::MAX / 2 + 1, u32::MAX / 2 + 1]"#,
        checked_total(&[u32::MAX / 2 + 1, u32::MAX / 2 + 1]),
        Err("overflow at index 1".to_string())
    );
}

#[test]
fn a_long_input_that_fits() {
    check!(
        r#"a million ones"#,
        checked_total(&vec![1u32; 1_000_000]),
        Ok(1_000_000)
    );
}

#[test]
fn a_two_digit_index() {
    let mut xs = vec![1u32; 40];
    xs.push(u32::MAX);
    check!(
        r#"[1; 40] then u32::MAX"#,
        checked_total(&xs),
        Err("overflow at index 40".to_string())
    );
}

#[test]
fn random_inputs_match_a_plain_loop() {
    let mut rng = anneal_prelude::Rng::new(9031);
    for _ in 0..300 {
        let n = rng.below(12);
        let xs: Vec<u32> = rng
            .vec::<i64>(n, 0, u32::MAX as i64 / 2)
            .into_iter()
            .map(|x| x as u32)
            .collect();
        let mut total = 0u32;
        let mut want = None;
        for (i, &x) in xs.iter().enumerate() {
            match total.checked_add(x) {
                Some(t) => total = t,
                None => {
                    want = Some(i);
                    break;
                }
            }
        }
        let want = match want {
            Some(i) => Err(format!("overflow at index {i}")),
            None => Ok(total),
        };
        check!(format!("xs {:?}", xs), checked_total(&xs), want);
    }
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
