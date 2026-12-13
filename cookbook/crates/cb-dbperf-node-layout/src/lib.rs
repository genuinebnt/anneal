//! # Cache-conscious node layouts
//!
//! Use case: a B-tree lookup, a fence-key directory over an immutable table, or a dictionary lookup spends most of its time
//! waiting for memory, so the question is not "how many comparisons" but "how many cache lines, and can the CPU overlap them".
//! Two families are measured:
//!
//! - `search`: a sorted array of `u32` keys searched four ways: `std`'s binary search, a branchless lower bound, an
//!   **Eytzinger** (breadth-first) layout with prefetch, and a **static B-tree** whose 16-key nodes are one cache line each and
//!   are searched with a SIMD compare (AVX2 or NEON, a portable loop otherwise). Every search returns the smallest key
//!   at least as large as the query, checked against `slice::partition_point` on a sorted vector.
//! - `sweep`: the same static tree with nodes from 64 bytes to 16 KiB, each searched by a linear SIMD count or by a binary
//!   search inside the node, to see where the best node size is on a given machine.
//! - `strpage`: a 4 KiB slotted page of string keys, searched plain, with the common prefix stored once (**prefix truncation**),
//!   and with a **hint array** of leading 4-byte heads that narrows the binary search before any key is compared.
//!
//! Each search is timed two ways, because they answer different questions: *throughput* (queries are independent, so the CPU
//! overlaps their misses) and *latency* (each query depends on the last result, so it cannot).

pub mod search;
pub mod strpage;
pub mod sweep;

#[cfg(test)]
mod tests {
    use super::search::*;
    use super::strpage::*;
    use perf_measure::rng::Rng;

    fn keys(n: usize, seed: u64) -> Vec<u32> {
        let mut rng = Rng(seed);
        let mut v: Vec<u32> = (0..n).map(|_| rng.below(u32::MAX as u64 - 1) as u32).collect();
        v.sort();
        v.dedup();
        v
    }

    fn queries(sorted: &[u32], seed: u64) -> Vec<u32> {
        let mut rng = Rng(seed);
        let mut q = vec![0, 1, u32::MAX - 1, u32::MAX - 2];
        for &k in sorted.iter().take(2000) {
            q.extend([k.saturating_sub(1), k, (k + 1).min(u32::MAX - 1)]);
        }
        q.extend((0..2000).map(|_| rng.below(u32::MAX as u64 - 1) as u32));
        if let (Some(&a), Some(&b)) = (sorted.first(), sorted.last()) {
            q.extend([a.saturating_sub(1), b, (b + 1).min(u32::MAX - 1)]);
        }
        q
    }

    const SIZES: [usize; 16] = [0, 1, 2, 3, 15, 16, 17, 31, 32, 255, 256, 257, 4095, 4096, 4097, 100_003];

    #[test]
    fn every_search_matches_the_oracle() {
        for (i, &n) in SIZES.iter().enumerate() {
            let s = keys(n, 100 + i as u64);
            let e = Eytzinger::build(&s);
            let t = STree::build(&s);
            for x in queries(&s, 7) {
                let want = oracle(&s, x);
                assert_eq!(std_search(&s, x), want, "std n={n} x={x}");
                assert_eq!(branchy(&s, x), want, "branchy n={n} x={x}");
                assert_eq!(branchless(&s, x), want, "branchless n={n} x={x}");
                assert_eq!(branchless_unchecked(&s, x), want, "branchless unchecked n={n} x={x}");
                assert_eq!(e.search(x, false), want, "eytzinger n={n} x={x}");
                assert_eq!(e.search(x, true), want, "eytzinger+prefetch n={n} x={x}");
                assert_eq!(t.search(x, false), want, "stree portable n={n} x={x}");
                assert_eq!(t.search(x, true), want, "stree simd n={}, x={x}", s.len());
            }
        }
    }

    #[test]
    fn every_node_size_matches_the_oracle() {
        use super::sweep::WideTree;
        fn check<const K: usize>(s: &[u32], qs: &[u32]) {
            let t = WideTree::<K>::build(s);
            for &x in qs {
                let want = oracle(s, x);
                assert_eq!(t.search_scan(x), want, "scan K={K} n={} x={x}", s.len());
                assert_eq!(t.search_binary(x), want, "binary K={K} n={} x={x}", s.len());
            }
        }
        for (i, &n) in SIZES.iter().enumerate() {
            let s = keys(n, 100 + i as u64);
            let qs = queries(&s, 7);
            check::<16>(&s, &qs);
            check::<32>(&s, &qs);
            check::<256>(&s, &qs);
            check::<4096>(&s, &qs);
        }
    }

    #[test]
    fn stree_height_grows_by_sixteen() {
        assert_eq!(STree::build(&keys(16, 1)).height(), 1);
        assert_eq!(STree::build(&keys(17, 1)).height(), 2);
        assert_eq!(STree::build(&keys(256, 1)).height(), 2);
        assert_eq!(STree::build(&keys(257, 1)).height(), 3);
    }

    #[test]
    fn node_is_one_cache_line() {
        assert_eq!(std::mem::size_of::<[u32; 16]>(), 64);
        let t = STree::build(&keys(1000, 3));
        assert!(t.height() >= 2);
    }

    fn rand_keys(rng: &mut Rng, n: usize, prefix: &[u8], alphabet: u64) -> Vec<Vec<u8>> {
        let mut v: Vec<Vec<u8>> = (0..n)
            .map(|_| {
                let len = rng.below(10) as usize;
                let mut k = prefix.to_vec();
                k.extend((0..len).map(|_| rng.below(alphabet) as u8));
                k
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    #[test]
    fn pages_match_binary_search_on_random_key_sets() {
        let mut rng = Rng(9);
        for round in 0..400 {
            let prefix: &[u8] = [&b""[..], b"user/", b"user/00", b"\x00\x00"][round % 4];
            let n = [0, 1, 2, 5, 16, 17, 40, 90][round % 8];
            let keys = rand_keys(&mut rng, n, prefix, [2, 3, 256][round % 3]);
            let pages: Vec<Page> = [Kind::Plain, Kind::Prefix, Kind::PrefixHints].iter().map(|&k| Page::build(&keys, k)).collect();
            let mut targets: Vec<Vec<u8>> = keys.clone();
            for k in &keys {
                let mut a = k.clone();
                a.push(0);
                targets.push(a);
                let mut b = k.clone();
                b.pop();
                targets.push(b);
            }
            targets.extend(rand_keys(&mut rng, 20, prefix, 3));
            targets.extend(rand_keys(&mut rng, 20, b"", 256));
            targets.push(vec![]);
            targets.push(vec![0xFF; 5]);
            for t in &targets {
                let want = keys.binary_search(t);
                for p in &pages {
                    assert_eq!(p.search(t), want, "round {round} target {t:?}");
                }
            }
        }
    }

    #[test]
    fn prefix_truncation_saves_bytes_and_keeps_the_order() {
        let keys: Vec<Vec<u8>> = (0..60).map(|i| format!("customer/region-7/order-{i:04}").into_bytes()).collect();
        let (plain, pre) = (Page::build(&keys, Kind::Plain), Page::build(&keys, Kind::Prefix));
        assert!(pre.bytes() * 10 < plain.bytes() * 7, "{} vs {}", pre.bytes(), plain.bytes());
        assert_eq!(pre.len(), 60);
    }
}
