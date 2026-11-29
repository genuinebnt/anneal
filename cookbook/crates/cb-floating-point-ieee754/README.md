# cb-floating-point-ieee754

IEEE 754 from the bits up. It decodes floats by hand and builds addition and multiplication out of integers, in all
five rounding modes. Then it looks at what that means in practice: ulps, cancellation, FMA, summation, comparison
and printing.

Everything is checked. The 8-bit minifloat is checked exhaustively: every pair of operands, every mode, against an
independent reference. binary16 is checked on random pairs, and the hand decoder against the hardware on random
f64 and f32 bit patterns.

This was once a single 1,000-line example file with eight numbered sections. It is now a crate: the float machinery
in four modules, and the checks for each section in their own folder. The behaviour and the checks are the same as
before. `src/lib.rs` keeps the original header, which lists the eight sections.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-floating-point-ieee754   # run every section and print what it found
cargo test --release -p cb-floating-point-ieee754  # the same checks, one test each, plus unit tests
```

## Reading order

Read the library in the header's order: from bits, to arithmetic, to the spacing of floats, to accurate sums.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the public API. |
| `src/layout.rs` | Section 1. `Layout` (exponent and mantissa bits), decode and encode, and the exact value of a code. |
| `src/soft.rs` | Section 2. `round_pack`, the heart of every FPU, then `soft_add` and `soft_mul` built on it. |
| `src/ulp.rs` | Section 3. `next_up`, `next_down`, `ulp`, a monotone integer key, and a sound `approx_eq`. |
| `src/compensated.rs` | Sections 5 and 6. Exact product errors, Kahan's determinant, and five ways to sum. |

Then the checks, one file per section or pair of sections.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The seeded generator, the list of checks and `run`, which the binary calls. |
| `src/checks/layouts.rs` | Section 1: the hand decoder against `to_bits` and `from_bits`, and gradual underflow. |
| `src/checks/reference.rs` | The independent reference for soft float: a table of every value, searched by mode. |
| `src/checks/soft.rs` | Section 2: the exhaustive minifloat, random binary16, and ties to even. |
| `src/checks/ulps.rs` | Sections 3 and 4: neighbours against std, 0.1 + 0.2, and catastrophic cancellation. |
| `src/checks/compensated.rs` | Sections 5 and 6: Dekker against FMA, `fsum` against an i128 oracle, measured errors. |
| `src/checks/pitfalls.rs` | Sections 7 and 8: NaN, signed zero, total order, hash keys, casts, and round-trip printing. |
| `src/main.rs` | The binary: runs the checks in order and prints their lines. |
| `tests/checks.rs` | One test for each check, and one that pins the numbers the binary prints. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

`soft` uses `layout`; `ulp` and `compensated` use only std. Sections 4, 7 and 8 need no code of their own beyond
std, so they are only checks.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it found. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each
returns the lines it reports, and the binary prints them.

The binary threads one seeded generator through six checks in a row. A test that starts each check from the seed
draws different cases. So `tests/checks.rs` also runs the binary's exact sequence and checks the numbers it prints.

The reference table lives with the checks, not the library, on purpose. It must share no code with `round_pack`,
or a bug in one could hide in the other.

`checks/ulps.rs` and the `comparison_pitfalls` check turn some clippy lints off. They write `nan != nan`, `0.0 == -0.0` and `(1e16 + 1.0) - 1e16`
on purpose: those surprises are what the sections teach.

## What is public

- `Layout` with `new`, `bias`, `emin`, `total_bits`, `inf_code` and `nan_code`; the layouts `F64`, `F32`, `F16` and
  `MINI8`; and `value`, which reads a code exactly.
- `Mode`, `MODES`, `soft_add` and `soft_mul`.
- The ulp functions: `next_up`, `next_down`, `ulp`, `order_key`, `ulps_between` and `approx_eq`.
- The compensated functions: `two_prod_fma`, `naive_det`, `kahan_det`, and the sums `naive_sum`, `neumaier_sum` and
  `fsum`.
- `checks`, which the binary and the tests need.

`decode`, `encode`, `Parts` and `round_pack` stay inside the crate. A caller works with codes and `value`. So do
`two_prod_dekker`, `kahan_sum` and `pairwise_sum`: the checks compare them with the public ones, but a caller has no
reason to pick them over FMA, Neumaier or `fsum`.
