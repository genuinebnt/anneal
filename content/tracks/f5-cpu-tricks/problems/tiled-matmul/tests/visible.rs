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
fn two_by_two() {
    check!(
        r#"[[1, 2], [3, 4]] x [[5, 6], [7, 8]]"#,
        matmul(&[1.0, 2.0, 3.0, 4.0], &[5.0, 6.0, 7.0, 8.0], 2),
        vec![19.0, 22.0, 43.0, 50.0]
    );
}

#[test]
fn empty() {
    check!(r#"n = 0"#, matmul(&[], &[], 0), Vec::<f32>::new());
}

#[test]
fn one_by_one() {
    check!(r#"[3] x [4]"#, matmul(&[3.0], &[4.0], 1), vec![12.0]);
}

#[test]
fn identity() {
    let a = matrix(40, 5);
    let mut id = vec![0.0f32; 1600];
    for i in 0..40 {
        id[i * 41] = 1.0;
    }
    check!(
        r#"a x identity = a, n = 40"#,
        matmul(&a, &id, 40),
        a.clone()
    );
}

#[test]
fn not_a_multiple_of_the_tile() {
    let (a, b) = (matrix(70, 1), matrix(70, 2));
    check!(
        r#"n = 70 against the naive product"#,
        matmul(&a, &b, 70),
        naive(&a, &b, 70)
    );
}

#[test]
fn at_least_four_times_faster_at_384() {
    let n = 384;
    let (a, b) = (matrix(n, 11), matrix(n, 12));
    check!(
        "the same product",
        matmul(&a, &b, n) == naive(&a, &b, n),
        true
    );
    anneal_prelude::assert_faster(
        "384 x 384 matrix product",
        4.0,
        5,
        || naive(&a, &b, n),
        || matmul(&a, &b, n),
    );
}
