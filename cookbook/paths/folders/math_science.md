# Chapter `math_science`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`decimal_fixed_point_money`](../../examples/math_science/decimal_fixed_point_money.rs) | intermediate | money done right: integer minor units, decimal fixed point, rounding modes, allocation, ledgers. |
| 2 | [`prng_zoo`](../../examples/math_science/prng_zoo.rs) | intermediate | a PRNG zoo: LCG, xorshift64*, SplitMix64, PCG32, ChaCha8, and how to test them. |
| 3 | [`space_filling_curves_zorder_hilbert`](../../examples/math_science/space_filling_curves_zorder_hilbert.rs) | intermediate | space-filling curves: Morton/Z-order, Hilbert, BIGMIN/LITMAX, range decomposition, data-skipping layouts. |
| 4 | [`bigint_arithmetic`](../../examples/math_science/bigint_arithmetic.rs) | advanced | arbitrary-precision unsigned integers: limbs, Karatsuba, Knuth division, gcd. |
| 5 | [`computational_geometry`](../../examples/math_science/computational_geometry.rs) | advanced | computational geometry: exact predicates, hulls, triangulations, collision. |
| 6 | [`floating_point_ieee754`](../../examples/math_science/floating_point_ieee754.rs) | advanced | IEEE 754 in depth: bit layouts, soft-float rounding, ulps, cancellation, summation, comparison, round-trip printing. |
| 7 | [`number_theory_primes`](../../examples/math_science/number_theory_primes.rs) | advanced | number-theory toolkit: sieves (plain/odd/wheel/segmented/linear), phi & mu, Pollard-Brent, CRT, BSGS, Tonelli-Shanks, Fibonacci doubling, Josephus, Pell, Collatz, Lucas. |
| 8 | [`numerics_and_math`](../../examples/math_science/numerics_and_math.rs) | advanced | numerical methods and floating-point wisdom, each checked against a closed form. |
| 9 | [`physics_simulation`](../../examples/math_science/physics_simulation.rs) | advanced | physics simulation: integrators, fixed timestep, cloth, collisions, N-body. |
| 10 | [`spatial_search_structures`](../../examples/math_science/spatial_search_structures.rs) | advanced | spatial search structures: k-d tree, quadtree, STR R-tree, grid hash, BK-tree, VP-tree. |
