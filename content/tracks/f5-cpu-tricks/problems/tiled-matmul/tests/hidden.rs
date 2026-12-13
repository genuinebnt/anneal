use solution::*;

/// What the starter does, kept here so the test can time against it and check answers with it.
#[allow(dead_code)]
fn naive(a: &[f32], b: &[f32], n: usize) -> Vec<f32> {
    let mut c = vec![0.0f32; n * n];
    for i in 0..n {
        for j in 0..n {
            let mut sum = 0.0f32;
            for k in 0..n {
                sum += a[i * n + k] * b[k * n + j];
            }
            c[i * n + j] = sum;
        }
    }
    c
}

/// Small whole numbers, so every sum is exact and the two orders of adding agree to the last bit.
#[allow(dead_code)]
fn matrix(n: usize, seed: u64) -> Vec<f32> {
    let mut rng = anneal_prelude::Rng::new(seed);
    (0..n * n).map(|_| rng.int(-4, 4) as f32).collect()
}

#[test]
fn exactly_one_tile() {
    let (a, b) = (matrix(32, 3), matrix(32, 4));
    check!(
        r#"n = 32 against naive"#,
        matmul(&a, &b, 32),
        naive(&a, &b, 32)
    );
}

#[test]
fn one_more_than_a_tile() {
    let (a, b) = (matrix(33, 5), matrix(33, 6));
    check!(
        r#"n = 33 against naive"#,
        matmul(&a, &b, 33),
        naive(&a, &b, 33)
    );
}

#[test]
fn one_less_than_two_tiles() {
    let (a, b) = (matrix(63, 7), matrix(63, 8));
    check!(
        r#"n = 63 against naive"#,
        matmul(&a, &b, 63),
        naive(&a, &b, 63)
    );
}

#[test]
fn several_tiles() {
    let (a, b) = (matrix(130, 9), matrix(130, 10));
    check!(
        r#"n = 130 against naive"#,
        matmul(&a, &b, 130),
        naive(&a, &b, 130)
    );
}

#[test]
fn zero_matrix() {
    let b = matrix(10, 1);
    check!(r#"a = 0"#, matmul(&vec![0.0; 100], &b, 10), vec![0.0; 100]);
}

#[test]
fn negative_and_fractional_values() {
    check!(
        r#"entries -1.5 and 0.25"#,
        matmul(&[-1.5, 0.25, 0.25, -1.5], &[0.25, -1.5, -1.5, 0.25], 2),
        vec![
            -0.375 + -0.375,
            2.25 + 0.0625,
            0.0625 + 2.25,
            -0.375 + -0.375
        ]
    );
}

#[test]
fn a_row_vector_shape_is_not_special() {
    check!(
        r#"n = 1 with negative numbers"#,
        matmul(&[-3.0], &[-5.0], 1),
        vec![15.0]
    );
}

#[test]
fn random_sizes_match_the_naive_product() {
    let mut rng = anneal_prelude::Rng::new(9505);
    for _ in 0..80 {
        let n = rng.int(0, 70) as usize;
        let (a, b) = (
            matrix(n, rng.int(1, 1 << 30) as u64),
            matrix(n, rng.int(1, 1 << 30) as u64),
        );
        check!(
            format!("{n} x {n} matrices"),
            matmul(&a, &b, n),
            naive(&a, &b, n)
        );
    }
}
