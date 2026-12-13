//! RECIPE 830 (bits): bit manipulation with REAL examples: permission flag sets (what `bitflags` generates) and IPv4/IPv6 CIDR with longest-prefix match.
//! LEVEL: intermediate
//! Use in: permission systems, routers and firewalls, IP address management.   Run: cargo run --release --example bit_manipulation_real_world
//! COMMON USES: feature/permission flag sets, longest-prefix match in IP routing tables, firewall and access-control rule sets,
//! aggregating IP prefixes in address management.
#![allow(dead_code)]
//!
//! WHAT: examples/algorithms/bit_tricks.rs is the *toolbox* (popcount, SWAR, Morton, PDEP/PEXT, clmul...). This set is the *applications*: fifteen
//! small, self-contained sections in nine files, each a real use of bits, each with an ORACLE (an obviously-correct slow version, an exhaustive loop, or seeded random
//! inputs). To avoid duplication it only re-derives a trick when the application needs it; see also
//! examples/algorithms/heuristics_zoo.rs (Held-Karp TSP as an exact oracle) and examples/data_structures/bitset_rank_select_roaring.rs (the full
//! rank/select + Roaring story; section 12 is the 40-line version). Interview versions: examples/interview/key_bit_tricks_questions.rs and key_bit_tricks_with_rust_pitfalls.rs.
//! This file: section 1, a flag set written by hand (no macro) so you see the mechanism, and section 2, CIDR masks, containment, aggregation
//! and longest-prefix match (a linear scan as the oracle, then a bitwise trie).
//!
//! THE SET: the bit-manipulation applications are split by topic, one file each. Sections keep their numbers, so "section 12"
//! means that section, in whichever file holds it:
//!   bit_manipulation_real_world                             1 flag sets, 2 CIDR and longest-prefix match
//!   bit_manipulation_real_world_packed_headers_and_ids      3 packed headers and a toy CPU, 4 Snowflake and ULID ids
//!   bit_manipulation_real_world_bit_streams                 5 varint, zigzag, Elias-gamma and Rice bit streams
//!   bit_manipulation_real_world_chess_attacks               6 chess bitboards, part one: attack sets and magic bitboards
//!   bit_manipulation_real_world_chess_perft                 6 chess bitboards, part two: move generation and perft
//!   bit_manipulation_real_world_bitmask_dp_and_popcount     7 bitmask DP (TSP, subset sum, SOS), 8 Gray code, reversal, popcount
//!   bit_manipulation_real_world_branchless_xor_and_subsets  9 branchless tricks, 10 XOR tricks, 11 submasks and Gosper's hack
//!   bit_manipulation_real_world_bitmaps_and_sudoku          12 bitmap index, Bloom filter, rank/select, 13 Sudoku masks
//!   bit_manipulation_real_world_endianness_and_pitfalls     14 endianness, 15 Rust pitfalls
//!
//! RUST NOTES: shifting by >= the bit width PANICS in debug builds and is masked (wraps the count) in release: never write `1u32 << n` with n possibly 32;
//! use `checked_shl`, or branch (section 2 shows the prefix-mask case). `<<` on signed integers never checks lost bits, only the shift COUNT.
//! Edition 2024: `gen` is reserved, so generators are called `next_id`.
//! Read: https://graphics.stanford.edu/~seander/bithacks.html  https://doc.rust-lang.org/std/primitive.u32.html
//! (Henry S. Warren, Hacker's Delight 2nd ed.; Knuth TAOCP 4A 7.1.3 cited by title only.)
//!
//! TRY NEXT:
//!   - [S] In `Cidr::mask`, replace the `low_bits` formulation with `u128::MAX << (width - len)` and run the CIDR section in a debug build: which prefix length panics, and why does release hide it?
//!   - [M] Give `Perms` a `FromStr` that parses "READ | WRITE" (refuse unknown names, as `from_bits` refuses unknown bits) and round-trip every value through `names`.
//!   - [A] PROJECT: build a tiny firewall: load a few thousand CIDR rules into `PrefixTrie`, aggregate them with `aggregate`, and compare lookup cost against a Roaring-style index from examples/data_structures/bitset_rank_select_roaring.rs; add a Bloom pre-filter and measure the false-positive cost.

use std::collections::{BTreeSet, HashMap};
use std::ops::{BitAnd, BitOr, Not};

// =====================================================================================================================
// Plumbing: seeded xorshift.
// =====================================================================================================================
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    /// Random word with each bit set with probability about 2^-k (k=1: dense half, k=3: sparse).
    fn sparse(&mut self, k: u32) -> u64 {
        let mut w = self.next();
        for _ in 1..k {
            w &= self.next();
        }
        w
    }
}

/// Iterate the set bits of a word, lowest first: `x &= x - 1` clears the lowest set bit, `trailing_zeros` locates it.
/// Cost is O(popcount), not O(64): this is the loop behind every bitset iterator (Roaring, chess move generators, ...).
struct BitIter(u64);
impl Iterator for BitIter {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        if self.0 == 0 {
            return None;
        }
        let i = self.0.trailing_zeros();
        self.0 &= self.0 - 1;
        Some(i)
    }
}

// =====================================================================================================================
// 1. Permission / feature flags: what the `bitflags` crate generates, written by hand (no macro) so you see the mechanism.
// =====================================================================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
struct Perms(u32);
impl Perms {
    const READ: Perms = Perms(1 << 0);
    const WRITE: Perms = Perms(1 << 1);
    const EXEC: Perms = Perms(1 << 2);
    const DELETE: Perms = Perms(1 << 3);
    const ADMIN: Perms = Perms(1 << 4);
    const ALL: Perms = Perms(0b1_1111);
    const NAMES: [&'static str; 5] = ["READ", "WRITE", "EXEC", "DELETE", "ADMIN"];
    /// Unknown bits are dropped: a flag type must never hold a combination it has no name for (bitflags `from_bits_truncate`).
    const fn from_bits_truncate(b: u32) -> Perms {
        Perms(b & Self::ALL.0)
    }
    /// `from_bits` refuses unknown bits instead (use when parsing untrusted input).
    const fn from_bits(b: u32) -> Option<Perms> {
        if b & !Self::ALL.0 == 0 {
            Some(Perms(b))
        } else {
            None
        }
    }
    const fn contains(self, o: Perms) -> bool {
        self.0 & o.0 == o.0
    }
    const fn intersects(self, o: Perms) -> bool {
        self.0 & o.0 != 0
    }
    const fn difference(self, o: Perms) -> Perms {
        Perms(self.0 & !o.0)
    }
    const fn toggle(self, o: Perms) -> Perms {
        Perms(self.0 ^ o.0)
    }
    fn names(self) -> Vec<&'static str> {
        BitIter(self.0 as u64)
            .map(|i| Self::NAMES[i as usize])
            .collect()
    }
}
impl BitOr for Perms {
    type Output = Perms;
    fn bitor(self, o: Perms) -> Perms {
        Perms(self.0 | o.0)
    }
}
impl BitAnd for Perms {
    type Output = Perms;
    fn bitand(self, o: Perms) -> Perms {
        Perms(self.0 & o.0)
    }
}
impl Not for Perms {
    type Output = Perms;
    fn not(self) -> Perms {
        Perms(!self.0 & Self::ALL.0)
    } // complement WITHIN the universe, not 32 bits
}

fn section1_flags() {
    // Oracle: a BTreeSet<u32> of flag indices. Exhaustive over all 32 x 32 pairs of flag sets.
    let to_set = |p: Perms| -> BTreeSet<u32> { (0..5).filter(|i| p.0 >> i & 1 == 1).collect() };
    for a in 0..32u32 {
        for b in 0..32u32 {
            let (pa, pb) = (Perms(a), Perms(b));
            let (sa, sb) = (to_set(pa), to_set(pb));
            assert_eq!(
                to_set(pa | pb),
                sa.union(&sb).copied().collect::<BTreeSet<_>>()
            );
            assert_eq!(
                to_set(pa & pb),
                sa.intersection(&sb).copied().collect::<BTreeSet<_>>()
            );
            assert_eq!(
                to_set(pa.difference(pb)),
                sa.difference(&sb).copied().collect::<BTreeSet<_>>()
            );
            assert_eq!(
                to_set(pa.toggle(pb)),
                sa.symmetric_difference(&sb)
                    .copied()
                    .collect::<BTreeSet<_>>()
            );
            assert_eq!(pa.contains(pb), sb.is_subset(&sa));
            assert_eq!(pa.intersects(pb), !sa.is_disjoint(&sb));
        }
        assert_eq!(
            to_set(!Perms(a)),
            (0..5).filter(|i| a >> i & 1 == 0).collect::<BTreeSet<_>>()
        );
    }
    assert_eq!(Perms::from_bits(0b100000), None);
    assert_eq!(Perms::from_bits_truncate(0xFFFF_FFFF), Perms::ALL);
    let rw = Perms::READ | Perms::WRITE;
    assert_eq!(rw.names(), ["READ", "WRITE"]);
    assert!(rw.contains(Perms::READ) && !rw.contains(Perms::READ | Perms::EXEC));
    // Iteration over set bits of arbitrary u64 words versus the 64-step loop.
    let mut r = Rng(0xA11CE);
    for k in 1..5 {
        for _ in 0..2000 {
            let w = r.sparse(k);
            let fast: Vec<u32> = BitIter(w).collect();
            let slow: Vec<u32> = (0..64).filter(|i| w >> i & 1 == 1).collect();
            assert_eq!(fast, slow);
            assert_eq!(fast.len() as u32, w.count_ones());
        }
    }
    println!(
        "1. flags: Perms {:?} = {:?}; BitIter ok on 8000 words",
        rw,
        rw.names()
    );
}

// =====================================================================================================================
// 2. IPv4 / IPv6 CIDR: masks, containment, aggregation, longest-prefix match (linear scan vs bitwise trie).
// One type for both: the address lives in the low `width` bits of a u128 (width 32 or 128).
// =====================================================================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
struct Cidr {
    addr: u128, // host bits already zeroed
    len: u8,
    width: u8,
}
/// Low `n` bits set. `1 << 128` would panic in debug, so n >= 128 is special-cased.
fn low_bits(n: u32) -> u128 {
    if n >= 128 {
        u128::MAX
    } else {
        (1u128 << n) - 1
    }
}
impl Cidr {
    fn new(addr: u128, len: u8, width: u8) -> Cidr {
        assert!(len <= width && width <= 128);
        let c = Cidr {
            addr: 0,
            len,
            width,
        };
        Cidr {
            addr: addr & c.mask(),
            ..c
        }
    }
    /// Network mask: `len` ones followed by host zeros, inside the width. len == 0 is the classic trap (`!0 << width` shift overflow).
    fn mask(&self) -> u128 {
        low_bits(self.width as u32) & !low_bits((self.width - self.len) as u32)
    }
    fn contains_addr(&self, a: u128) -> bool {
        a & self.mask() == self.addr
    }
    fn contains(&self, o: &Cidr) -> bool {
        o.len >= self.len && o.addr & self.mask() == self.addr
    }
    fn parse_v4(s: &str) -> Option<Cidr> {
        let (ip, len) = s.split_once('/')?;
        let ip: std::net::Ipv4Addr = ip.parse().ok()?;
        let len: u8 = len.parse().ok()?;
        (len <= 32).then(|| Cidr::new(u32::from(ip) as u128, len, 32))
    }
    fn show_v4(&self) -> String {
        format!(
            "{}/{}",
            std::net::Ipv4Addr::from(self.addr as u32),
            self.len
        )
    }
}

/// Remove covered prefixes, then merge sibling pairs into their parent, until nothing changes. Output is minimal for the covered address set.
fn aggregate(mut v: Vec<Cidr>) -> Vec<Cidr> {
    loop {
        v.sort();
        v.dedup();
        // Sorted by (addr, len): a covering prefix always precedes the prefixes it covers.
        let mut kept: Vec<Cidr> = Vec::new();
        for p in v {
            if kept.last().is_none_or(|l| !l.contains(&p)) {
                kept.push(p);
            }
        }
        // Siblings: same length, differ only in the last network bit, the first of them having that bit = 0.
        let mut merged: Vec<Cidr> = Vec::new();
        let mut changed = false;
        let mut i = 0;
        while i < kept.len() {
            if i + 1 < kept.len() {
                let (a, b) = (kept[i], kept[i + 1]);
                if a.len == b.len && a.len > 0 && a.addr ^ b.addr == 1u128 << (a.width - a.len) {
                    merged.push(Cidr {
                        len: a.len - 1,
                        ..a
                    });
                    changed = true;
                    i += 2;
                    continue;
                }
            }
            merged.push(kept[i]);
            i += 1;
        }
        v = merged;
        if !changed {
            return v;
        }
    }
}

/// Binary trie over address bits, MSB first. A node stores an optional value; lookup remembers the deepest value seen on the path.
struct PrefixTrie {
    child: Vec<[u32; 2]>, // 0 = none (root is index 0 and never a child)
    val: Vec<Option<u32>>,
    width: u8,
}
impl PrefixTrie {
    fn new(width: u8) -> Self {
        PrefixTrie {
            child: vec![[0, 0]],
            val: vec![None],
            width,
        }
    }
    fn bit(&self, addr: u128, i: u32) -> usize {
        (addr >> (self.width as u32 - 1 - i) & 1) as usize
    }
    fn insert(&mut self, p: Cidr, v: u32) {
        let mut n = 0usize;
        for i in 0..p.len as u32 {
            let b = self.bit(p.addr, i);
            if self.child[n][b] == 0 {
                self.child.push([0, 0]);
                self.val.push(None);
                self.child[n][b] = (self.child.len() - 1) as u32;
            }
            n = self.child[n][b] as usize;
        }
        self.val[n] = Some(v);
    }
    /// Longest-prefix match: (matched length, value). O(width) regardless of table size.
    fn lookup(&self, addr: u128) -> Option<(u32, u32)> {
        let (mut n, mut best) = (0usize, self.val[0].map(|v| (0, v)));
        for i in 0..self.width as u32 {
            let c = self.child[n][self.bit(addr, i)];
            if c == 0 {
                break;
            }
            n = c as usize;
            if let Some(v) = self.val[n] {
                best = Some((i + 1, v));
            }
        }
        best
    }
}

fn random_prefix(r: &mut Rng, width: u8) -> Cidr {
    let len = if width == 32 {
        r.range(4, 28)
    } else {
        r.range(8, 64)
    } as u8;
    let addr = ((r.next() as u128) << 64 | r.next() as u128) & low_bits(width as u32);
    // Cluster the high bits so prefixes overlap and siblings occur (otherwise aggregation has nothing to do).
    let clustered = addr & !(low_bits(width as u32) >> 3) | (addr & 0xFF) << (width as u32 - 11);
    Cidr::new(clustered, len, width)
}

fn section2_cidr() {
    assert_eq!(Cidr::new(0, 0, 32).mask(), 0);
    assert_eq!(Cidr::new(0, 32, 32).mask(), 0xFFFF_FFFF);
    assert_eq!(Cidr::new(0, 24, 32).mask(), 0xFFFF_FF00);
    assert_eq!(Cidr::new(0, 128, 128).mask(), u128::MAX);
    // Overflow demo: the std way to express "shift that may reach the width".
    assert_eq!(u32::MAX.checked_shl(32), None);
    let c = Cidr::parse_v4("10.1.2.77/24").unwrap();
    assert_eq!(c.show_v4(), "10.1.2.0/24");
    assert!(c.contains_addr(u32::from(std::net::Ipv4Addr::new(10, 1, 2, 255)) as u128));
    assert!(!c.contains_addr(u32::from(std::net::Ipv4Addr::new(10, 1, 3, 0)) as u128));
    assert!(Cidr::parse_v4("1.2.3.4/33").is_none());
    let v6: std::net::Ipv6Addr = "2001:db8::1".parse().unwrap();
    let p6 = Cidr::new(u128::from(v6), 32, 128);
    assert!(p6.contains_addr(u128::from(
        "2001:db8:ffff::9".parse::<std::net::Ipv6Addr>().unwrap()
    )));
    assert!(!p6.contains_addr(u128::from(
        "2001:db9::1".parse::<std::net::Ipv6Addr>().unwrap()
    )));
    // Hand-made aggregation: four /26 siblings collapse to one /24; a covered /32 disappears.
    let four: Vec<Cidr> = [
        "192.168.0.0/26",
        "192.168.0.64/26",
        "192.168.0.128/26",
        "192.168.0.192/26",
        "192.168.0.7/32",
    ]
    .iter()
    .map(|s| Cidr::parse_v4(s).unwrap())
    .collect();
    let agg = aggregate(four);
    assert_eq!(
        agg.iter().map(Cidr::show_v4).collect::<Vec<_>>(),
        ["192.168.0.0/24"]
    );

    let mut r = Rng(0xC1D8);
    for &width in &[32u8, 128] {
        for round in 0..30 {
            let n = 5 + (round * 7) % 120;
            let prefixes: Vec<Cidr> = (0..n).map(|_| random_prefix(&mut r, width)).collect();
            let agg = aggregate(prefixes.clone());
            assert!(agg.len() <= prefixes.len());
            // Aggregated prefixes are pairwise non-nested.
            for (i, a) in agg.iter().enumerate() {
                for b in &agg[i + 1..] {
                    assert!(!a.contains(b) && !b.contains(a));
                }
            }
            // Oracle 1: same set of covered addresses (probe near prefixes and uniformly).
            for _ in 0..600 {
                let base = prefixes[r.below(n as u64) as usize];
                let probe = if r.below(2) == 0 {
                    base.addr
                        | (((r.next() as u128) << 64 | r.next() as u128)
                            & !base.mask()
                            & low_bits(width as u32))
                } else {
                    ((r.next() as u128) << 64 | r.next() as u128) & low_bits(width as u32)
                };
                assert_eq!(
                    prefixes.iter().any(|p| p.contains_addr(probe)),
                    agg.iter().any(|p| p.contains_addr(probe))
                );
            }
            // Oracle 2: longest-prefix match, trie vs linear scan, on the UNIQUE normalised table.
            let table: HashMap<Cidr, u32> = prefixes
                .iter()
                .enumerate()
                .map(|(i, p)| (*p, i as u32))
                .collect();
            let mut trie = PrefixTrie::new(width);
            for (p, v) in &table {
                trie.insert(*p, *v);
            }
            for _ in 0..600 {
                let base = prefixes[r.below(n as u64) as usize];
                let probe = base.addr
                    | (((r.next() as u128) << 64 | r.next() as u128)
                        & !base.mask()
                        & low_bits(width as u32));
                let linear = table
                    .iter()
                    .filter(|(p, _)| p.contains_addr(probe))
                    .max_by_key(|(p, _)| p.len)
                    .map(|(p, v)| (p.len as u32, *v));
                assert_eq!(trie.lookup(probe), linear);
            }
        }
    }
    println!(
        "2. cidr: aggregation + trie LPM agree with linear scans (IPv4 and IPv6, 60 random tables)"
    );
}

fn main() {
    section1_flags();
    section2_cidr();
    println!("all flag-set and CIDR sections verified");
}
