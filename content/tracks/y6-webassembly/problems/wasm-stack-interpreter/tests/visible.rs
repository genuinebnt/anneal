use solution::*;

#[test]
fn add_two_params() {
    check!(
        r#"local.get 0, local.get 1, i32.add"#,
        run(
            &[Func {
                params: 2,
                results: 1,
                locals: 0,
                code: vec![0x20, 0x00, 0x20, 0x01, 0x6A, 0x0B]
            }],
            0,
            &[2, 3],
            100000
        ),
        Ok(vec![5])
    );
}

#[test]
fn constants() {
    check!(
        r#"positive and negative i32.const"#,
        (
            run(
                &[Func {
                    params: 0,
                    results: 1,
                    locals: 0,
                    code: vec![0x41, 0x2A, 0x0B]
                }],
                0,
                &[],
                100000
            ),
            run(
                &[Func {
                    params: 0,
                    results: 1,
                    locals: 0,
                    code: vec![0x41, 0x7F, 0x0B]
                }],
                0,
                &[],
                100000
            )
        ),
        (Ok(vec![42]), Ok(vec![-1]))
    );
}

#[test]
fn loop_sums_one_to_n() {
    check!(
        r#"block + loop + br_if + br"#,
        (
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 1,
                    code: vec![
                        0x02, 0x40, 0x03, 0x40, 0x20, 0x00, 0x45, 0x0D, 0x01, 0x20, 0x01, 0x20,
                        0x00, 0x6A, 0x21, 0x01, 0x20, 0x00, 0x41, 0x01, 0x6B, 0x21, 0x00, 0x0C,
                        0x00, 0x0B, 0x0B, 0x20, 0x01, 0x0B
                    ]
                }],
                0,
                &[10],
                100000
            ),
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 1,
                    code: vec![
                        0x02, 0x40, 0x03, 0x40, 0x20, 0x00, 0x45, 0x0D, 0x01, 0x20, 0x01, 0x20,
                        0x00, 0x6A, 0x21, 0x01, 0x20, 0x00, 0x41, 0x01, 0x6B, 0x21, 0x00, 0x0C,
                        0x00, 0x0B, 0x0B, 0x20, 0x01, 0x0B
                    ]
                }],
                0,
                &[0],
                100000
            )
        ),
        (Ok(vec![55]), Ok(vec![0]))
    );
}

#[test]
fn if_else_abs() {
    check!(
        r#"if (result i32) ... else ... end"#,
        (
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 0,
                    code: vec![
                        0x20, 0x00, 0x41, 0x00, 0x48, 0x04, 0x7F, 0x41, 0x00, 0x20, 0x00, 0x6B,
                        0x05, 0x20, 0x00, 0x0B, 0x0B
                    ]
                }],
                0,
                &[-5],
                100000
            ),
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 0,
                    code: vec![
                        0x20, 0x00, 0x41, 0x00, 0x48, 0x04, 0x7F, 0x41, 0x00, 0x20, 0x00, 0x6B,
                        0x05, 0x20, 0x00, 0x0B, 0x0B
                    ]
                }],
                0,
                &[7],
                100000
            ),
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 0,
                    code: vec![
                        0x20, 0x00, 0x41, 0x00, 0x48, 0x04, 0x7F, 0x41, 0x00, 0x20, 0x00, 0x6B,
                        0x05, 0x20, 0x00, 0x0B, 0x0B
                    ]
                }],
                0,
                &[0],
                100000
            )
        ),
        (Ok(vec![5]), Ok(vec![7]), Ok(vec![0]))
    );
}

#[test]
fn recursion() {
    check!(
        r#"factorial through call 0"#,
        (
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 0,
                    code: vec![
                        0x20, 0x00, 0x45, 0x04, 0x7F, 0x41, 0x01, 0x05, 0x20, 0x00, 0x20, 0x00,
                        0x41, 0x01, 0x6B, 0x10, 0x00, 0x6C, 0x0B, 0x0B
                    ]
                }],
                0,
                &[5],
                100000
            ),
            run(
                &[Func {
                    params: 1,
                    results: 1,
                    locals: 0,
                    code: vec![
                        0x20, 0x00, 0x45, 0x04, 0x7F, 0x41, 0x01, 0x05, 0x20, 0x00, 0x20, 0x00,
                        0x41, 0x01, 0x6B, 0x10, 0x00, 0x6C, 0x0B, 0x0B
                    ]
                }],
                0,
                &[10],
                100000
            )
        ),
        (Ok(vec![120]), Ok(vec![3628800]))
    );
}

#[test]
fn unreachable_traps() {
    check!(
        r#"an error, not a panic"#,
        run(
            &[Func {
                params: 0,
                results: 0,
                locals: 0,
                code: vec![0x00, 0x0B]
            }],
            0,
            &[],
            100000
        ),
        Err(Trap::Unreachable)
    );
}

#[test]
fn infinite_loop_runs_out_of_fuel() {
    check!(
        r#"loop { br 0 }"#,
        run(
            &[Func {
                params: 0,
                results: 0,
                locals: 0,
                code: vec![0x03, 0x40, 0x0C, 0x00, 0x0B, 0x0B]
            }],
            0,
            &[],
            1000
        ),
        Err(Trap::OutOfFuel)
    );
}
