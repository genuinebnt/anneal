//! # Vectorized execution, measured
//!
//! Use case: `SELECT SUM(a * b) FROM t WHERE x < :c1 AND y < :c2` over millions of rows. Every column-store and most modern
//! engines run it in batches. The question is what batching buys, which batch size, and when a plainer loop wins. Variants:
//!
//! - `volcano`: one row per `next()` call through `Box<dyn Operator>` (scan, filter, filter, project, sum). The interpretation
//!   overhead of the classic iterator model.
//! - `vectorized(v)`: the same operators over vectors of `v` values, each operator a tight loop; the filter produces a
//!   **selection vector** (the positions that passed) with a branch-free append, the next filter reads only those positions.
//! - `bitmap(v)`: a filter writes one bit per row; later stages iterate the set bits.
//! - `predicated`: no selection at all: compute `a * b` for every row and add it multiplied by the 0 or 1 of the predicate.
//!   Costs the same at every selectivity.
//! - `fused`: one loop with an `if` per row, what a compiler for the query would emit.
//!
//! All return the same `u64` as `oracle`. Selectivity decides which wins: that is the point of the sweep.

pub mod columns;
pub mod exec;

#[cfg(test)]
mod tests {
    use super::columns::Table;
    use super::exec::*;

    #[test]
    fn every_variant_matches_the_oracle() {
        for n in [0usize, 1, 2, 63, 64, 65, 1000, 4097, 50_000] {
            let t = Table::generate(n, 3 + n as u64);
            for (c1, c2) in [(0, 0), (0, 1000), (1000, 0), (1000, 1000), (1, 1000), (10, 500), (500, 500), (990, 999), (999, 1)] {
                let want = oracle(&t, c1, c2);
                assert_eq!(volcano(&t, c1, c2), want, "volcano n={n} {c1} {c2}");
                assert_eq!(predicated(&t, c1, c2), want, "predicated n={n} {c1} {c2}");
                assert_eq!(fused(&t, c1, c2), want, "fused n={n} {c1} {c2}");
                for v in [1usize, 2, 7, 16, 64, 100, 1024, 65_536, 1_000_000] {
                    assert_eq!(vectorized(&t, c1, c2, v), want, "vectorized v={v} n={n} {c1} {c2}");
                    assert_eq!(bitmap(&t, c1, c2, v), want, "bitmap v={v} n={n} {c1} {c2}");
                }
            }
        }
    }

    #[test]
    fn heavy_projection_variants_match_the_oracle() {
        for n in [0usize, 1, 64, 5000] {
            let t = Table::generate(n, 8);
            for (c1, c2) in [(0, 0), (1000, 1000), (100, 900), (700, 300)] {
                for rounds in [0u32, 1, 16] {
                    let want = oracle_heavy(&t, c1, c2, rounds);
                    assert_eq!(vectorized_heavy(&t, c1, c2, rounds, 256), want);
                    assert_eq!(vectorized_heavy(&t, c1, c2, rounds, 1), want);
                    assert_eq!(predicated_heavy(&t, c1, c2, rounds), want);
                }
            }
        }
    }

    #[test]
    fn selectivity_is_what_the_threshold_says() {
        let t = Table::generate(200_000, 1);
        let pass = t.x.iter().filter(|&&x| x < 100).count() as f64 / t.len() as f64;
        assert!((pass - 0.1).abs() < 0.01, "{pass}");
    }

    /// Direction only, wide margin: batching removes the per-row dynamic call.
    #[test]
    fn vectors_beat_one_row_at_a_time() {
        use perf_measure::harness::{bench, Config};
        use perf_measure::stats::summarize;
        let t = Table::generate(1 << 20, 5);
        let cfg = Config::quick();
        let slow = summarize(&bench(&cfg, || volcano(&t, 500, 500)).ns_per_iter).median;
        let fast = summarize(&bench(&cfg, || vectorized(&t, 500, 500, 1024)).ns_per_iter).median;
        assert!(slow > fast * 2.0, "volcano {slow} ns, vectorized {fast} ns");
    }
}
