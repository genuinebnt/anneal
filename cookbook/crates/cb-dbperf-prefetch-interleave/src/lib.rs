//! # Hiding memory latency in lookups
//!
//! Use case: a hash join probes a table of 100 million rows with millions of keys, or an index serves a batch of point
//! lookups. Each lookup is a few dependent cache misses at about 80 to 100 ns each, while the core could issue ten misses at
//! once. The program's job is to give the core independent work to overlap. Three tools, in rising order of effort:
//!
//! - **Look-ahead prefetch** (`table::probe_lookahead`): while probing key `i`, prefetch the slot of key `i + d`. One extra line
//!   of code. Works when each lookup needs one miss, as a hash probe does.
//! - **Group prefetching** (`table::probe_group`): compute the slots of `G` keys and prefetch them all, then probe them all.
//! - **AMAC, asynchronous memory access chaining** (`tree::lookup_amac`): `G` lookups in flight, each a small state machine; a
//!   step examines a node already prefetched, picks the next node, prefetches it and moves on to the next lookup. Needed when a
//!   lookup takes a variable number of dependent misses, as a search tree or a chained hash bucket does, because a fixed group
//!   cannot be written when lookups finish at different times.
//!
//! The distance or group size is a tuning knob. `adaptive` shows the rule ClickHouse uses (measure the cost of the first
//! iterations, derive the distance) and checks it against a sweep.
//!
//! Every variant returns exactly what a plain loop of single lookups returns, including for absent keys and batches that do
//! not divide the group size.

pub mod adaptive;
pub mod prefetch;
pub mod table;
pub mod tree;

#[cfg(test)]
mod tests {
    use super::adaptive::distance;
    use super::table::*;
    use super::tree::*;
    use perf_measure::rng::Rng;

    fn table(n: usize, seed: u64) -> (Table, Vec<u64>) {
        let mut rng = Rng(seed);
        let keys: Vec<u64> = (0..n).map(|_| 1 + rng.below(1 << 40)).collect();
        let mut t = Table::with_capacity(n);
        for (i, &k) in keys.iter().enumerate() {
            t.insert(k, i as u32);
        }
        (t, keys)
    }

    fn probes(keys: &[u64], m: usize, seed: u64) -> Vec<u64> {
        let mut rng = Rng(seed);
        // Half present, half absent, with repeats and the reserved zero key.
        let mut q: Vec<u64> = (0..m).map(|i| if i % 2 == 0 && !keys.is_empty() { keys[rng.below(keys.len() as u64) as usize] } else { 1 + rng.below(1 << 40) }).collect();
        if m > 3 {
            q[1] = 0;
            q[2] = q[0];
        }
        q
    }

    #[test]
    fn table_variants_match_sequential_lookups() {
        for (n, m) in [(0usize, 0usize), (1, 1), (10, 7), (1000, 999), (5000, 5001), (64, 4096)] {
            let (t, keys) = table(n, 5 + n as u64);
            let q = probes(&keys, m, 9);
            let want: Vec<Option<u32>> = q.iter().map(|&k| t.get(k)).collect();
            let mut out = vec![];
            probe_plain(&t, &q, &mut out);
            assert_eq!(out, want, "plain n={n} m={m}");
            for d in [0usize, 1, 2, 7, 64, 100_000] {
                probe_lookahead(&t, &q, d, &mut out);
                assert_eq!(out, want, "lookahead d={d} n={n} m={m}");
            }
            probe_adaptive(&t, &q, &mut out);
            assert_eq!(out, want, "adaptive n={n} m={m}");
            for d in [0usize, 1, 16, 100_000] {
                use super::prefetch::*;
                macro_rules! check {
                    ($($f:ident),*) => {$(
                        probe_lookahead_form::<$f>(&t, &q, d, &mut out);
                        assert_eq!(out, want, "form {} d={d} n={n} m={m}", stringify!($f));
                    )*};
                }
                check!(NONE, REGISTER, OFFSET, SCALED, L2, STREAM);
            }
            for g in [0usize, 1, 2, 3, 8, 64, 100_000] {
                probe_group(&t, &q, g, &mut out);
                assert_eq!(out, want, "group g={g} n={n} m={m}");
            }
        }
    }

    #[test]
    fn present_keys_find_their_last_inserted_value() {
        let mut t = Table::with_capacity(4);
        t.insert(5, 1);
        t.insert(5, 2);
        assert_eq!(t.get(5), Some(2));
        assert_eq!(t.get(0), None);
        assert_eq!(t.get(6), None);
    }

    fn tree(n: usize, seed: u64) -> (Tree, Vec<u64>) {
        let mut rng = Rng(seed);
        let keys: Vec<u64> = (0..n).map(|_| 1 + rng.below(1 << 30)).collect();
        (Tree::build(&keys), keys)
    }

    #[test]
    fn amac_matches_sequential_lookups_for_every_lane_count() {
        for (n, m) in [(0usize, 5usize), (1, 1), (2, 9), (100, 50), (3000, 2999), (3000, 4096)] {
            let (t, keys) = tree(n, 3 + n as u64);
            let mut rng = Rng(77);
            let q: Vec<u64> = (0..m).map(|i| if i % 2 == 0 && n > 0 { keys[rng.below(n as u64) as usize] } else { 1 + rng.below(1 << 30) }).collect();
            let want: Vec<bool> = q.iter().map(|&k| t.contains(k)).collect();
            let mut out = vec![];
            lookup_plain(&t, &q, &mut out);
            assert_eq!(out, want);
            for g in [0usize, 1, 2, 3, 7, 16, 64, 256, 5000] {
                lookup_amac(&t, &q, g, &mut out);
                assert_eq!(out, want, "g={g} n={n} m={m}");
            }
        }
    }

    #[test]
    fn tree_is_deep_and_complete() {
        let (t, keys) = tree(20_000, 1);
        let mut distinct = keys.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(t.len(), distinct.len());
        assert!(t.depth() > 20, "random BST is deep: {}", t.depth());
        assert!(distinct.iter().all(|&k| t.contains(k)));
    }

    #[test]
    fn adaptive_distance_rule() {
        assert_eq!(distance(100.0, 4, 32), 4);
        assert_eq!(distance(10.0, 4, 32), 32);
        assert_eq!(distance(20.0, 4, 32), 20);
        assert_eq!(distance(0.0, 4, 32), 32);
        assert_eq!(distance(1000.0, 4, 32), 4);
    }

    /// Direction only, with a wide margin: 16 lanes beat one lookup at a time on a tree bigger than the cache.
    #[test]
    fn amac_beats_sequential_on_a_large_tree() {
        use perf_measure::harness::{bench, Config};
        use perf_measure::stats::summarize;
        let (t, keys) = tree(1 << 20, 11);
        let q: Vec<u64> = keys.iter().step_by(64).cloned().collect();
        let (mut a, mut b) = (vec![], vec![]);
        let cfg = Config::quick();
        let plain = summarize(&bench(&cfg, || { lookup_plain(&t, &q, &mut a); a.len() }).ns_per_iter).median;
        let amac = summarize(&bench(&cfg, || { lookup_amac(&t, &q, 16, &mut b); b.len() }).ns_per_iter).median;
        assert_eq!(a, b);
        assert!(plain > amac * 1.3, "plain {plain} ns, amac {amac} ns");
    }
}
