# cb-dbperf-vectorized-engine

Vectorized execution, measured. Crate 5 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

One query, `SELECT SUM(a * b) FROM t WHERE x < :c1 AND y < :c2`, over 8 million rows, in these forms: `volcano` (one row per call through
`Box<dyn Operator>`), `vectorized(v)` (vectors of `v` rows, selection vectors with a branch-free append), `bitmap(v)`, `predicated` (compute
all, multiply by the predicate), `fused` (one loop, `if` per row), and a heavy-projection pair (`vectorized_heavy`, `predicated_heavy`) where the
projection costs 16 dependent steps. All are checked against `oracle` for 9 sizes (0 to 50,000), 9 threshold pairs including empty
and full, and vector sizes 1 to 1,000,000.

## Run it

```sh
cargo run --release -p cb-dbperf-vectorized-engine     # about 60 seconds
cargo test --release -p cb-dbperf-vectorized-engine    # 4 checks
```

## What one run showed

4 vCPU x86-64 VM with AVX2, ns per input row, columns of 8 M `u32`. Numbers move 10 to 30 percent between runs.

| Execution model (both predicates keep 50%) | ns per row |
|---|---|
| volcano, one row per virtual call | 20.8 |
| vectorized, v=1024, selection vectors | 2.3 |
| vectorized, bitmaps | 2.3 |
| predicated | 0.86 |
| fused, branches | 5.7 |

- Batching is a 9x gain over tuple-at-a-time here (20.8 to 2.3 ns), almost all of it the removed virtual call and per-row control flow.
- **The honest result:** the plain branch-free predicated loop beat every selection scheme (0.86 ns), because this projection (one
  multiply) is cheaper than building and reading a selection vector, and the compiler vectorizes it. It lost only at 1 percent selectivity
  on the first predicate (1.10 against 0.91 ns).
- The fused loop with branches was the worst non-interpreted form at 30 to 99 percent selectivity (4 to 5.6 ns): the predicate is
  unpredictable and each mispredicted branch costs more than the whole branch-free row. At 1 percent it was as good as anything (1.05).
- Selection vectors get worse as selectivity rises (0.91 ns at 1 percent to 4.4 at 99): there is more to append and gather. Bitmaps stay flat
  (about 2.5) because they cost the same per row, and they win above about 60 percent.
- Vector size: v=256 was best (1.33 ns) and v=64 to 4,096 stayed within a factor of two; a vector as large as the table (8 M, 64 MiB of
  intermediates) cost 4.2 ns. The sweet spot is where the intermediates stay in L1 or L2. The bump at v=1024 (2.2 against 1.3 at 256) is
  unexplained here; it is the sort of detail to check with counters.
- **When the projection is expensive** (16 dependent steps, standing in for a decimal divide or a string function), selection wins at every
  selectivity tested: 1.25 against 6.33 ns at 0.5 percent kept, 4.4 against 6.4 at 49.5 percent. The rule that falls out: predicate-and-multiply is
  right when the work per row is cheap; select first when it is not.

## Not done

Hardware counters (branch misses to confirm the fused-loop explanation), SIMD compress filters with AVX-512 and NEON (see
`cb-scan-kernels-runtime-filters` for the AVX2 version), late materialization across wider tables, compiled execution against these
(`cb-query-compilation-data-centric-codegen`), strings, and the M4: its wider core and 128 KiB L1 data cache should move the best vector
size and the branch crossovers. See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
