"""Adds problems to the F5 track that was partly written by hand: only the new problem folders are written, and the
existing ones are left alone (f5.py would delete the hand-written ones)."""
import os
import author
from author import T, write_problem

NAIVE = """
/// `c = a * b` for row-major `n` x `n` matrices.
pub fn matmul(a: &[f32], b: &[f32], n: usize) -> Vec<f32> {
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
"""


def tiled(tile="32", accumulate="+=", edge_j="(jj + TILE).min(n)", edge_i="(ii + TILE).min(n)"):
    return """
const TILE: usize = """ + tile + """;

/// `c = a * b` for row-major `n` x `n` matrices.
pub fn matmul(a: &[f32], b: &[f32], n: usize) -> Vec<f32> {
    let mut c = vec![0.0f32; n * n];
    for ii in (0..n).step_by(TILE) {
        for kk in (0..n).step_by(TILE) {
            for jj in (0..n).step_by(TILE) {
                for i in ii..""" + edge_i + """ {
                    for k in kk..(kk + TILE).min(n) {
                        let aik = a[i * n + k];
                        let crow = &mut c[i * n + jj..i * n + """ + edge_j + """];
                        let brow = &b[k * n + jj..k * n + """ + edge_j + """];
                        for (cv, bv) in crow.iter_mut().zip(brow) {
                            *cv """ + accumulate + """ aik * bv;
                        }
                    }
                }
            }
        }
    }
    c
}
"""


HEAD = """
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
"""

RANDOM = """
#[test]
fn random_sizes_match_the_naive_product() {
    let mut rng = anneal_prelude::Rng::new(9505);
    for _ in 0..80 {
        let n = rng.int(0, 70) as usize;
        let (a, b) = (matrix(n, rng.int(1, 1 << 30) as u64), matrix(n, rng.int(1, 1 << 30) as u64));
        check!(format!("{n} x {n} matrices"), matmul(&a, &b, n), naive(&a, &b, n));
    }
}
"""

problem = dict(
    slug="tiled-matmul", title="Matrix multiply that fits the cache", mode="write", level="hard", stage="cache-and-simd",
    tags=["cache blocking", "loop tiling", "matrix multiply", "locality", "autovectorization"],
    teaches=["The textbook triple loop reads `b` down a column, one cache line per element, and runs at memory speed on a matrix that does not fit the cache.",
             "Tiling splits the loops into blocks small enough that a block of each matrix stays in cache while it is reused.",
             "Making the inner loop run along rows (`c[i][j..]` += `a[i][k] * b[k][j..]`) lets the compiler use vector instructions.",
             "Edge tiles are where tiling goes wrong: when `n` is not a multiple of the tile, the last block is shorter."],
    statement="""
        `matmul(a, b, n)` returns the product of two row-major `n` x `n` matrices of `f32`. The starter is the
        textbook triple loop `i, j, k`. It is correct and slow: the inner loop reads `b[k * n + j]` for increasing `k`,
        a stride of `n` floats, so each read is a different cache line, and on a 384 x 384 matrix the whole of `b`
        has been evicted by the time the next column starts.

        Make it at least 4 times faster by blocking the loops into tiles that stay in cache, and by making the inner
        loop walk along rows. Keep the answer exactly the same: the tests use whole-number entries, so a different
        order of adding gives the same bits.

        `n` can be anything from 0 up, not only a multiple of your tile size.
    """,
    examples=[("n = 2, a = [1, 2, 3, 4], b = [5, 6, 7, 8]", "[19, 22, 43, 50]"), ("n = 0", "[]")],
    constraints=["std only, no unsafe needed", "n up to 512", "entries are finite f32"],
    starter=NAIVE,
    solution=tiled(),
    visible=[
        HEAD,
        T("two_by_two", "[[1, 2], [3, 4]] x [[5, 6], [7, 8]]", "matmul(&[1.0, 2.0, 3.0, 4.0], &[5.0, 6.0, 7.0, 8.0], 2)", "vec![19.0, 22.0, 43.0, 50.0]"),
        T("empty", "n = 0", "matmul(&[], &[], 0)", "Vec::<f32>::new()"),
        T("one_by_one", "[3] x [4]", "matmul(&[3.0], &[4.0], 1)", "vec![12.0]"),
        T("identity", "a x identity = a, n = 40", "matmul(&a, &id, 40)", "a.clone()",
          setup="let a = matrix(40, 5);\nlet mut id = vec![0.0f32; 1600];\nfor i in 0..40 {\n    id[i * 41] = 1.0;\n}"),
        T("not_a_multiple_of_the_tile", "n = 70 against the naive product", "matmul(&a, &b, 70)", "naive(&a, &b, 70)", setup="let (a, b) = (matrix(70, 1), matrix(70, 2));"),
        """
        #[test]
        fn at_least_four_times_faster_at_384() {
            let n = 384;
            let (a, b) = (matrix(n, 11), matrix(n, 12));
            check!("the same product", matmul(&a, &b, n) == naive(&a, &b, n), true);
            anneal_prelude::assert_faster("384 x 384 matrix product", 4.0, 5, || naive(&a, &b, n), || matmul(&a, &b, n));
        }
        """,
    ],
    hidden=[
        HEAD,
        T("exactly_one_tile", "n = 32 against naive", "matmul(&a, &b, 32)", "naive(&a, &b, 32)", setup="let (a, b) = (matrix(32, 3), matrix(32, 4));"),
        T("one_more_than_a_tile", "n = 33 against naive", "matmul(&a, &b, 33)", "naive(&a, &b, 33)", setup="let (a, b) = (matrix(33, 5), matrix(33, 6));"),
        T("one_less_than_two_tiles", "n = 63 against naive", "matmul(&a, &b, 63)", "naive(&a, &b, 63)", setup="let (a, b) = (matrix(63, 7), matrix(63, 8));"),
        T("several_tiles", "n = 130 against naive", "matmul(&a, &b, 130)", "naive(&a, &b, 130)", setup="let (a, b) = (matrix(130, 9), matrix(130, 10));"),
        T("zero_matrix", "a = 0", "matmul(&vec![0.0; 100], &b, 10)", "vec![0.0; 100]", setup="let b = matrix(10, 1);"),
        T("negative_and_fractional_values", "entries -1.5 and 0.25", "matmul(&[-1.5, 0.25, 0.25, -1.5], &[0.25, -1.5, -1.5, 0.25], 2)", "vec![-0.375 + -0.375, 2.25 + 0.0625, 0.0625 + 2.25, -0.375 + -0.375]"),
        T("a_row_vector_shape_is_not_special", "n = 1 with negative numbers", "matmul(&[-3.0], &[-5.0], 1)", "vec![15.0]"),
        RANDOM,
    ],
    hints=[("approach", "Keep a block of each matrix in cache and finish all the work on it before moving on: loop over tiles of `i`, `k` and `j`, then over the elements inside a tile."),
           ("rust", "Order the inner loops `i`, `k`, `j`. Then `a[i][k]` is one number for the whole inner loop, and `c[i][j..]` and `b[k][j..]` are rows that you can zip: `crow.iter_mut().zip(brow)`. Add into `c`, which starts at zero."),
           ("edge case", "The last tile can be short: use `(start + TILE).min(n)` for every upper bound. Accumulate with `+=`, since each `(i, j)` receives one contribution per `k` tile. For `n = 0` the loops do not run.")],
    notes=("""Three things are wrong with the triple loop for large `n`, and the fix touches each. The inner loop strides through `b` by `n` floats, so it loads a new cache line per element. Moving `k` outside `j` makes the inner loop walk rows of `b` and `c` in order, which also lets the compiler use vector instructions. And even then a whole row of `b` per `k` evicts the rows needed next, so splitting the loops into 32 x 32 tiles keeps three small blocks (12 KiB) in the L1 cache while all the work on them is done.

Real libraries (BLAS, `matrixmultiply`) go further: they pack tiles into contiguous buffers and use a hand-tuned micro-kernel with registers as the innermost tile. The order of additions for each element stays the same here, which is why the answer is bit-for-bit equal to the naive one.""", "O(n^3)", "O(n^2)"),
    follow_up="Try tiles of 8, 16, 64 and 128 and plot the time. Where does it stop improving, and what does that tell you about your cache sizes?",
    source="BLAS, matrixmultiply, 'What Every Programmer Should Know About Memory' (Drepper) section 6.2",
    related=["F2", "F1"],
    perf=dict(release=True),
    wrong=dict(
        drops_the_edge_tiles=tiled(edge_j="jj + TILE", edge_i="ii + TILE"),
        overwrites_instead_of_adding=tiled(accumulate="="),
        no_tiling_at_all=NAIVE,
    ),
)

if __name__ == "__main__":
    tdir = os.path.join(author.ROOT, "f5-cpu-tricks")
    write_problem(tdir, problem, 5)
    print("F5 tiled-matmul written; add the stage and run validate")
