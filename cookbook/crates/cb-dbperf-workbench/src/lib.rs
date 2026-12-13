//! # The performance loop on a database query
//!
//! Use case: a report query is slow and the owner has to say where the time goes and what to change first. The query is
//! the shape every analytics engine runs thousands of times a second:
//!
//! ```sql
//! SELECT c.region, SUM(o.qty * o.price)
//! FROM orders o JOIN customers c ON o.cust = c.id
//! WHERE o.day >= :lo AND o.day < :hi
//! GROUP BY c.region
//! ```
//!
//! It is written four times. Each version returns exactly the same rows as a slow, obviously correct oracle (`oracle`),
//! and each is timed per stage (filter, join, aggregate) so the table says which stage to attack. The method is the one in
//! `cb-perf-measure`: measure, find the stage, change one thing, re-measure, decide with a rank test and a minimum effect,
//! write the line in the notebook. This crate applies it to an engine and is the template every `cb-dbperf-*` crate uses.
//!
//! - `data`: seeded tables with a skewed customer key and orphan orders (an inner join must drop them).
//! - `query`: the four versions and the oracle.
//! - `notebook`: before and after, verdict, one line per change.
//! - `counts`: instruction counts through `valgrind --tool=cachegrind`, for a machine where time is noisy.
//! - `lookup`: point lookups (a key-value read path) with a latency histogram.
//! - `ab`: the same comparison over many processes with randomized memory layout, on a chosen class of core.

pub mod ab;
pub mod counts;
pub mod data;
pub mod lookup;
pub mod notebook;
pub mod query;

#[cfg(test)]
mod tests {
    use super::counts::parse_irefs;
    use super::data::*;
    use super::query::*;

    #[test]
    fn every_version_matches_the_oracle_on_edge_ranges() {
        let c = customers(500);
        let o = orders(20_000, &c);
        for (lo, hi) in [(0, 0), (5, 5), (0, DAYS), (100, 101), (DAYS - 1, DAYS), (900, 100), (0, 36), (1000, 1900)] {
            let want = oracle(&o, &c, lo, hi);
            for (name, f) in VARIANTS {
                assert_eq!(f(&o, &c, lo, hi).0, want, "{name} on [{lo},{hi})");
            }
        }
    }

    #[test]
    fn orphans_are_dropped_by_the_inner_join() {
        let c = customers(50);
        let o = orders(5_000, &c);
        let total: u64 = oracle(&o, &c, 0, DAYS).iter().map(|x| x.1).sum();
        let all: u64 = (0..o.cust.len()).map(|i| o.qty[i] as u64 * o.price[i] as u64).sum();
        assert!(o.cust.contains(&1), "the data has orphans");
        assert!(total < all);
    }

    #[test]
    fn flat_table_agrees_with_a_map_including_misses() {
        let c = customers(1000);
        let f = Flat::build(&c.rows);
        let m: std::collections::HashMap<u32, u8> = c.rows.iter().cloned().collect();
        for k in 0..4000u32 {
            assert_eq!(f.get(k), m.get(&k).copied(), "key {k}");
        }
    }

    #[test]
    fn data_is_deterministic() {
        let c = customers(100);
        let (a, b) = (orders(1000, &c), orders(1000, &c));
        assert_eq!(a.cust, b.cust);
        assert_eq!(a.price, b.price);
    }

    #[test]
    fn a_child_sample_round_trips_and_the_stages_of_v2_give_the_oracle() {
        use super::ab;
        let s = ab::parse("1500.5 2,9").unwrap();
        assert_eq!((s.ns, s.cpus.into_iter().collect::<Vec<_>>()), (1500.5, vec![2, 9]));
        assert!(ab::parse("").is_none());
        assert_eq!(ab::class_of("background"), Some(perf_measure::env::Qos::Background));
        let c = customers(500);
        let o = orders(10_000, &c);
        let sel = select_day(&o, 100, 1000);
        let (regs, vals) = probe_flat(&o, &Flat::build(&c.rows), &sel);
        assert_eq!(aggregate_array(&regs, &vals), oracle(&o, &c, 100, 1000));
    }

    #[test]
    fn instruction_count_parser() {
        assert_eq!(parse_irefs("==1== I   refs:      1,234,567\n"), Some(1_234_567));
        assert_eq!(parse_irefs("nothing"), None);
    }

    /// Direction only, with a wide margin: the columnar plan with a flat table beats the row store with std maps.
    #[test]
    fn columns_and_flat_join_are_faster_than_rows_with_std_maps() {
        use perf_measure::harness::{bench, Config};
        use perf_measure::stats::summarize;
        let c = customers(20_000);
        let o = orders(400_000, &c);
        let cfg = Config::quick();
        let slow = summarize(&bench(&cfg, || v0_rows_std(&o, &c, 1000, 1900).0).ns_per_iter).median;
        let fast = summarize(&bench(&cfg, || v2_flat_join(&o, &c, 1000, 1900).0).ns_per_iter).median;
        assert!(slow > fast * 1.3, "v0 {slow} ns, v2 {fast} ns");
    }

    #[test]
    fn lookup_matches_a_scan_and_histogram_has_all_samples() {
        use super::lookup::*;
        let kv = SortedKv::new(1000);
        assert_eq!(kv.get(3), Some(3 ^ 0xABCD));
        assert_eq!(kv.get(4), None);
        assert_eq!(closed_loop_latency(&kv, 500).len(), 500);
    }
}
