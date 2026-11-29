//! RECIPE 892 (math_science): IEEE 754 in depth: bit layouts, soft-float rounding, ulps, cancellation, summation, comparison, round-trip printing.
//! LEVEL: advanced
//! Use in: numeric code review, writing float tests, picking a summation algorithm, deciding when NOT to use floats (money).   Run: cargo run --release -p cb-floating-point-ieee754
//! COMMON USES: tolerance-based float tests, reproducible sums in databases/analytics (Kahan/pairwise/exact), sorting floats (total order), serialising floats losslessly (JSON, protobuf text), GPU/ML low-precision formats (binary16, bfloat, 8-bit floats), compilers deciding which float optimisations are legal.
//! Course: Goldberg, "What Every Computer Scientist Should Know About Floating-Point Arithmetic"; Kahan's notes on IEEE 754.
//!
//! WHAT, in order of the demo:
//!   1. Decode/encode by hand for any (exponent bits, mantissa bits) layout and check against `to_bits`/`from_bits`
//!      on random bit patterns of f64 and f32 (including subnormals, infinities, NaNs).
//!   2. SOFT FLOAT: addition and multiplication built from integer arithmetic only, for any small layout, with all
//!      five rounding modes (nearest-even, nearest-away, toward zero, up, down). The 8-bit minifloat (1-4-3) is checked
//!      EXHAUSTIVELY (all 65536 operand pairs, all modes) against an independent reference: exact f64 arithmetic
//!      (exact because operands are tiny) followed by "pick the nearest representable value" from a table of all codes.
//!      binary16 (1-5-10) is checked on random pairs. Soft ADD aligns its operands exactly in an i128, so it refuses
//!      layouts with a wide exponent (bfloat16, f32, f64); soft multiply has no such limit. Ties-to-even is the default
//!      because on varied data ties go up and down about equally often, so they do not push a sum one way (a particular
//!      input can still: the demo adds the same tie again and again and nearest-even never moves).
//!   3. ulp, next_up/next_down by bit twiddling (compared with std), and a monotone integer key that turns
//!      float comparison into integer comparison; ulp distance; why "relative + absolute + ulps" tolerance tests.
//!   4. Catastrophic cancellation: (1-cos x)/x^2 and the quadratic formula, naive vs stable.
//!   5. FMA: exact product error `fma(a,b,-a*b)`, checked against Dekker's FMA-free two_prod; Kahan's accurate 2x2 determinant.
//!   6. Summation: naive, Kahan, Neumaier, pairwise, and exact (Shewchuk partials, as in Python's `math.fsum`),
//!      with the exact one verified against i128 integer arithmetic and the others ranked by measured error. The exact one
//!      PANICS on finite input when a partial sum overflows, also in cases where the exact total would fit.
//!   7. Comparison pitfalls: NaN != NaN, `total_cmp`, signed zero, `min`/`max` with NaN, floats as hash keys.
//!   8. Shortest round-trip printing (Rust's `{}`/`{:?}`): parse(print(x)) == x for random bit patterns and no
//!      shorter digit string round-trips; why 0.1 + 0.2 != 0.3; why money should use integers (see `decimal_fixed_point_money`).
//! WHY: a double is a 53-bit significand scaled by a power of two. Every rounding error is "half an ulp", errors
//! accumulate predictably, and almost every surprise (0.1+0.2, NaN keys, non-associative sums) follows from that.
//! Read: https://docs.oracle.com/cd/E19957-01/806-3568/ncg_goldberg.html (Goldberg) and https://en.wikipedia.org/wiki/IEEE_754 and
//! https://en.wikipedia.org/wiki/Kahan_summation_algorithm and https://www.h-schmidt.net/FloatConverter/IEEE754.html (Shewchuk's "Adaptive Precision Floating-Point Arithmetic" cited by title only, not read)
//! TRY NEXT:
//!   - [S] Add a rounding-mode `Stochastic` variant to `round_pack` driven by a seeded xorshift; predict the mean error of summing 0.1 (in minifloat) 1000 times for it vs nearest-even, then measure with `soft_add` in a loop.
//!   - [S] Predict which of `naive`, `kahan`, `neumaier`, `pairwise` loses when all inputs are positive and equal in magnitude, then change `summation_study` to generate that data and check.
//!   - [M] Add a bfloat16 `Layout` (1-8-7) and verify `soft_mul` against f32 arithmetic rounded by `ref_round` on 20000 random pairs; what breaks about subnormals?
//!   - [M] Implement `soft_fma` (one rounding for a*b+c) with the integer pipeline of `round_pack` and prove it differs from `soft_add(soft_mul(a,b),c)` on an exhaustive 8-bit search.
//!   - [A] PROJECT: combine with `parallel_prefix_scan_reduction`: make a parallel float sum that is bit-identical for any thread count by summing a fixed binary tree (or exact `fsum`) and assert equality across 1..8 threads; compare cost against Neumaier.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the header's order: layout (bits to value), soft (arithmetic and rounding from integers),
// ulp (the spacing of floats and how to compare them), compensated (exact product errors and accurate sums). The
// cancellation, comparison and printing sections only use std, so they live in checks/ with the rest.
pub mod checks;
mod compensated; // two_prod, Kahan's determinant, naive/Kahan/Neumaier/pairwise sums and fsum
mod layout; // Layout, decode/encode, the exact value of a code
mod soft; // Mode, round_pack, soft_add, soft_mul
mod ulp; // next_up, next_down, ulp, order_key, ulps_between, approx_eq

pub use compensated::{fsum, kahan_det, naive_det, naive_sum, neumaier_sum, two_prod_fma};
pub use layout::{F16, F32, F64, Layout, MINI8, value};
pub use soft::{MODES, Mode, soft_add, soft_mul};
pub use ulp::{approx_eq, next_down, next_up, order_key, ulp, ulps_between};
