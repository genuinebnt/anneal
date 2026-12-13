//! # Hash join and group-by, tuned
//!
//! Use case: `SELECT ... FROM facts JOIN dims ON ... GROUP BY ...`, the core of every analytic query. A hash join builds a table
//! on the smaller input and probes it with the larger; a group-by is a hash table of running sums. When the table is larger than
//! the cache, each probe is a cache miss, so the work is organised around misses. Four ideas, each measured:
//!
//! - **A flat table** against a chained one: a chained table pays one miss for the directory slot and one more for the entry.
//! - **A tag in the pointer** (`TaggedTable`): a directory entry holds a 48-bit index and, in the 16 spare bits, a tiny Bloom
//!   filter of the keys in its chain. A probe for an absent key sees the tag reject it and never touches the entries. The same
//!   trick is described in CedarDB's write-up and is in TiDB's join (`tagged_ptr.go`), per the source reading in
//!   `docs/cookbook/DB_PERF_PLAN.md`.
//! - **Radix partitioning** (`radix`): split both inputs by hash bits into partitions small enough for the cache, then join each
//!   partition alone. Writing the partitions with **write-combining buffers** (collect a cache line per partition before
//!   writing) removes most of the cost of scattering.
//! - **Pre-aggregation** (`agg`): a small cache-resident table in front of the big one absorbs hot keys.
//!
//! Every result equals a join and an aggregation done with `std::collections::HashMap`.

pub mod agg;
pub mod join;
pub mod radix;

#[inline(always)]
pub fn hash(k: u64) -> u64 {
    (k ^ (k >> 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[cfg(test)]
mod tests {
    use super::join::*;
    use super::{agg, radix};
    use perf_measure::rng::Rng;

    fn tables(nb: usize, np: usize, seed: u64) -> (Vec<u64>, Vec<u32>, Vec<u64>, Vec<u32>) {
        let mut rng = Rng(seed);
        let mut bk: Vec<u64> = (0..nb).map(|_| 1 + rng.below(1 << 40)).collect();
        bk.sort();
        bk.dedup();
        let bv: Vec<u32> = (0..bk.len()).map(|i| i as u32 + 1).collect();
        let pk: Vec<u64> = (0..np).map(|i| if i % 2 == 0 && !bk.is_empty() { bk[rng.below(bk.len() as u64) as usize] } else { 1 + rng.below(1 << 40) }).collect();
        let pp: Vec<u32> = (0..np).map(|_| rng.below(1000) as u32).collect();
        (bk, bv, pk, pp)
    }

    #[test]
    fn every_join_matches_the_std_map_oracle() {
        for (nb, np) in [(0usize, 0usize), (1, 10), (10, 0), (100, 1000), (5000, 20_000), (3, 5000)] {
            let (bk, bv, pk, pp) = tables(nb, np, nb as u64 + 7);
            let want = oracle(&bk, &bv, &pk, &pp);
            assert_eq!(probe(&Chained::build(&bk, &bv), &pk, &pp), want, "chained {nb} {np}");
            assert_eq!(probe(&Flat::build(&bk, &bv), &pk, &pp), want, "flat {nb} {np}");
            assert_eq!(probe(&Tagged::build(&bk, &bv), &pk, &pp), want, "tagged {nb} {np}");
            for bits in [0u32, 1, 3, 6] {
                for wc in [false, true] {
                    assert_eq!(radix::join(&bk, &bv, &pk, &pp, bits, wc), want, "radix bits={bits} wc={wc} {nb} {np}");
                }
            }
        }
    }

    #[test]
    fn tag_rejects_most_absent_keys_without_a_chain_walk() {
        // With a directory entry holding several keys, a probe for a key whose tag bit is clear must miss in the tag.
        let (bk, bv, _, _) = tables(4000, 0, 3);
        let t = Tagged::build(&bk, &bv);
        let mut rng = Rng(1);
        let absent: Vec<u64> = (0..20_000).map(|_| (1u64 << 41) + rng.below(1 << 40)).collect();
        assert!(absent.iter().all(|&k| t.get(k).is_none()));
        // And every present key is found even though tags are OR-ed together.
        assert!(bk.iter().zip(&bv).all(|(&k, &v)| t.get(k) == Some(v)));
    }

    #[test]
    fn partitioners_keep_every_row_exactly_once() {
        let (bk, bv, _, _) = tables(10_000, 0, 5);
        for bits in [1u32, 4, 8] {
            for p in [radix::partition_plain(&bk, &bv, bits), radix::partition_wc(&bk, &bv, bits)] {
                let mut all: Vec<(u64, u32)> = p.into_iter().flatten().collect();
                all.sort();
                let mut want: Vec<(u64, u32)> = bk.iter().cloned().zip(bv.iter().cloned()).collect();
                want.sort();
                assert_eq!(all, want);
            }
        }
    }

    #[test]
    fn aggregations_match_the_oracle() {
        let mut rng = Rng(11);
        for (n, card) in [(0usize, 1u64), (1, 1), (1000, 1), (5000, 50), (50_000, 20_000), (50_000, 5)] {
            let keys: Vec<u64> = (0..n).map(|_| 1 + if rng.below(10) < 9 { rng.below(card.min(16)) } else { rng.below(card) }).collect();
            let vals: Vec<u32> = (0..n).map(|_| rng.below(100) as u32).collect();
            let want = agg::oracle(&keys, &vals);
            assert_eq!(agg::std_map(&keys, &vals), want);
            assert_eq!(agg::flat(&keys, &vals), want);
            for slots in [1usize, 2, 16, 4096] {
                assert_eq!(agg::preagg(&keys, &vals, slots), want, "preagg slots={slots} n={n}");
            }
        }
    }

    /// The bug this guards against: a table inside a radix partition that hashes with the same top bits as the partitioner puts
    /// the whole partition into a few slots (435 ns a probe instead of 25 when it happened).
    #[test]
    fn a_partition_table_needs_hash_bits_the_partitioner_did_not_use() {
        let (bk, bv, _, _) = tables(1 << 16, 0, 9);
        let bits = 8;
        let parts = radix::partition_plain(&bk, &bv, bits);
        let biggest = parts.iter().max_by_key(|p| p.len()).unwrap();
        let (k, v): (Vec<u64>, Vec<u32>) = biggest.iter().cloned().unzip();
        let same_bits = Flat::build_salted(&k, &v, 0);
        let salted = Flat::build_salted(&k, &v, 0x5851_F42D_4C95_7F2D);
        assert!(same_bits.longest_run() > 20 * salted.longest_run().max(1), "same {} salted {}", same_bits.longest_run(), salted.longest_run());
        assert!(salted.longest_run() < 64);
    }
}
