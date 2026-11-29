//! RECIPE 5355 (bits): branchless tricks checked exhaustively (abs, min, max, sign, lowest bit, powers of two), XOR tricks and the XOR linked list, submasks and Gosper's hack.
//! LEVEL: intermediate
//! Use in: hot loops without branches, interview bit questions, enumerating subsets and k-subsets.   Run: cargo run --release --example bit_manipulation_real_world_branchless_xor_and_subsets
//! COMMON USES: branch-free kernels (codecs, graphics), single-number and missing-number interview questions, parity, enumerating subsets of a mask or k-subsets in order.
#![allow(dead_code)]
//!
//! WHAT: section 9 writes abs, min, max, sign, lowest set bit, round up to a power of two and a floor average without a branch, and checks
//! every one on ALL 16-bit values (all 8-bit pairs for two-argument ones) plus random 64-bit values. Section 10: the XOR swap and its
//! aliasing pitfall (i == j zeroes the value), single number, missing number, parity, and a doubly linked list that stores prev XOR next.
//! Section 11 walks every submask of a mask with `sub = (sub - 1) & mask` and every k-subset in increasing order with Gosper's hack.
//! Each section is a real use of bits, and each has an ORACLE: an obviously-correct slow version, an exhaustive loop, or seeded
//! random inputs. examples/algorithms/bit_tricks.rs is the toolbox (popcount, SWAR, Morton, PDEP/PEXT, clmul...); this set is the
//! applications, and it only re-derives a trick when the application needs it.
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
//! See also: examples/interview/key_bit_tricks_questions.rs and key_bit_tricks_with_rust_pitfalls.rs (the interview versions).
//! Read: https://graphics.stanford.edu/~seander/bithacks.html
//! (Henry S. Warren, Hacker's Delight 2nd ed., cited by title only.)
//!
//! TRY NEXT:
//!   - [S] Replace `avg_floor` with the obvious `(a + b) / 2`. The 8-bit exhaustive loop still passes: which check fails, and what does a debug build do instead?
//!   - [M] Give `XorList` a `remove` of the node at an index, and walk the list both ways after each removal.
//!   - [S] Count with `gosper` how many 7-subsets of 20 bits have no two adjacent bits, and check the count with a filter.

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
}

// =====================================================================================================================
// 9. Branchless tricks, each verified exhaustively on 16-bit values (and 8-bit pairs for binary ops) and sampled over the full 64-bit range.
// =====================================================================================================================
fn abs_bl(x: i64) -> i64 {
    let m = x >> 63; // 0 or -1
    (x ^ m).wrapping_sub(m)
}
fn min_bl(x: i64, y: i64) -> i64 {
    y ^ ((x ^ y) & -((x < y) as i64))
}
fn max_bl(x: i64, y: i64) -> i64 {
    x ^ ((x ^ y) & -((x < y) as i64))
}
fn sign_bl(x: i64) -> i64 {
    (x >> 63) | (x.wrapping_neg() as u64 >> 63) as i64
}
#[allow(clippy::manual_isolate_lowest_one)] // `x & x.wrapping_neg()` is the trick this section teaches
fn lowest_bit(x: u64) -> u64 {
    x & x.wrapping_neg()
}
/// Smallest power of two >= x (x in 0..=2^63; 0 maps to 1 like `next_power_of_two`). Smear the top set bit downwards, then add one.
fn round_up_pow2(x: u64) -> u64 {
    let mut v = x.max(1) - 1;
    for s in [1, 2, 4, 8, 16, 32] {
        v |= v >> s;
    }
    v + 1
}
/// Average without the overflow of (a + b) / 2: shared bits plus half the differing bits.
fn avg_floor(a: u64, b: u64) -> u64 {
    (a & b) + ((a ^ b) >> 1)
}
fn is_pow2(x: u64) -> bool {
    x != 0 && x & (x - 1) == 0
}
fn cond_negate(x: i64, flag: bool) -> i64 {
    let m = -(flag as i64);
    (x ^ m).wrapping_sub(m)
}

fn section9_branchless() {
    for v in i16::MIN..=i16::MAX {
        let x = v as i64;
        assert_eq!(abs_bl(x), x.abs());
        assert_eq!(sign_bl(x), x.signum());
        assert_eq!(cond_negate(x, true), -x);
        assert_eq!(cond_negate(x, false), x);
        let u = v as u16 as u64;
        assert_eq!(
            lowest_bit(u),
            if u == 0 { 0 } else { 1 << u.trailing_zeros() }
        );
        assert_eq!(round_up_pow2(u), u.next_power_of_two());
        assert_eq!(is_pow2(u), u.count_ones() == 1);
    }
    for a in i8::MIN..=i8::MAX {
        for b in i8::MIN..=i8::MAX {
            let (x, y) = (a as i64, b as i64);
            assert_eq!((min_bl(x, y), max_bl(x, y)), (x.min(y), x.max(y)));
        }
    }
    for a in 0..=u8::MAX as u64 {
        for b in 0..=u8::MAX as u64 {
            assert_eq!(avg_floor(a, b), (a + b) / 2);
        }
    }
    let mut r = Rng(0xB4A7C);
    for _ in 0..200_000 {
        let (x, y) = (
            r.next() as i64 >> r.below(64),
            r.next() as i64 >> r.below(64),
        );
        assert_eq!(abs_bl(x), x.wrapping_abs());
        assert_eq!(sign_bl(x), x.signum());
        assert_eq!((min_bl(x, y), max_bl(x, y)), (x.min(y), x.max(y)));
        let (u, v) = (r.next() >> r.below(64), r.next() >> r.below(64));
        assert_eq!(avg_floor(u, v), ((u as u128 + v as u128) / 2) as u64);
        assert_eq!(
            lowest_bit(u),
            if u == 0 { 0 } else { 1 << u.trailing_zeros() }
        );
        let p = u >> 1; // keep within 2^63 so next_power_of_two does not overflow
        assert_eq!(round_up_pow2(p), p.next_power_of_two());
    }
    // The classic edge: abs(i64::MIN) has no positive counterpart; the trick wraps exactly like wrapping_abs.
    assert_eq!(abs_bl(i64::MIN), i64::MIN);
    assert_eq!(sign_bl(i64::MIN), -1);
    println!(
        "9. branchless: abs/min/max/sign/lowest/pow2/average exhaustive on 16-bit (8-bit pairs) + 200k random 64-bit"
    );
}

// =====================================================================================================================
// 10. XOR tricks: swap, single number, missing number, parity, and the XOR doubly linked list.
// =====================================================================================================================
#[allow(clippy::manual_swap)] // the XOR swap is the trick (and the pitfall) this section shows
fn xor_swap(v: &mut [u32], i: usize, j: usize) {
    v[i] ^= v[j];
    v[j] ^= v[i];
    v[i] ^= v[j];
}
fn single_number(xs: &[u32]) -> u32 {
    xs.iter().fold(0, |a, &x| a ^ x)
} // pairs cancel (x ^ x = 0), identity is 0
fn missing_number(xs: &[u32]) -> u32 {
    let n = xs.len() as u32;
    (0..=n).fold(0, |a, i| a ^ i) ^ single_number(xs)
}
fn parity(mut x: u64) -> u32 {
    x ^= x >> 32;
    x ^= x >> 16;
    x ^= x >> 8;
    x ^= x >> 4;
    x ^= x >> 2;
    x ^= x >> 1;
    (x & 1) as u32
}
/// XOR linked list: each node stores prev XOR next (as arena indices; 0 is the null sentinel). Walking needs the previous node to recover the next one.
/// In C this halves pointer storage; in Rust it needs raw pointers, so the educational version uses indices into a Vec (and the real one is `unsafe`).
struct XorList {
    nodes: Vec<(u32, u32)>, // (value, link) ; node 0 is the sentinel
    head: u32,
    tail: u32,
}
impl XorList {
    fn new() -> Self {
        XorList {
            nodes: vec![(0, 0)],
            head: 0,
            tail: 0,
        }
    }
    fn push_back(&mut self, v: u32) {
        let id = self.nodes.len() as u32;
        self.nodes.push((v, self.tail)); // prev = tail, next = 0
        if self.tail != 0 {
            self.nodes[self.tail as usize].1 ^= id; // tail's next was 0, so xor-ing in `id` sets next = id
        } else {
            self.head = id;
        }
        self.tail = id;
    }
    fn walk(&self, from_head: bool) -> Vec<u32> {
        let (mut cur, mut prev) = (if from_head { self.head } else { self.tail }, 0u32);
        let mut out = Vec::new();
        while cur != 0 {
            out.push(self.nodes[cur as usize].0);
            let next = self.nodes[cur as usize].1 ^ prev;
            prev = cur;
            cur = next;
        }
        out
    }
}

fn section10_xor() {
    let mut r = Rng(0x0DD);
    let mut v = vec![5, 9, 5];
    xor_swap(&mut v, 0, 1);
    assert_eq!(v, [9, 5, 5]);
    xor_swap(&mut v, 1, 1);
    assert_eq!(
        v[1], 0,
        "PITFALL: xor-swapping an element with itself zeroes it (std::mem::swap / slice::swap have no such bug)"
    );
    for _ in 0..2000 {
        let n = 1 + r.below(30) as usize;
        let pairs: Vec<u32> = (0..n).map(|_| r.below(1000) as u32).collect();
        let lone = r.below(1000) as u32 + 1000;
        let mut xs: Vec<u32> = pairs.iter().chain(&pairs).copied().chain([lone]).collect();
        for i in (1..xs.len()).rev() {
            xs.swap(i, r.below(i as u64 + 1) as usize);
        }
        assert_eq!(single_number(&xs), lone);
        // missing number among 0..=n
        let m = n as u32;
        let hole = r.below(m as u64 + 1) as u32;
        let mut full: Vec<u32> = (0..=m).filter(|&x| x != hole).collect();
        for i in (1..full.len()).rev() {
            full.swap(i, r.below(i as u64 + 1) as usize);
        }
        assert_eq!(missing_number(&full), hole);
        let w = r.next();
        assert_eq!(parity(w), w.count_ones() & 1);
    }
    let mut l = XorList::new();
    let vals: Vec<u32> = (0..50).map(|_| r.below(1000) as u32).collect();
    vals.iter().for_each(|&x| l.push_back(x));
    assert_eq!(l.walk(true), vals);
    assert_eq!(
        l.walk(false),
        vals.iter().rev().copied().collect::<Vec<_>>()
    );
    println!(
        "10. xor: swap pitfall demonstrated, single/missing number and parity verified, XOR list walks both ways"
    );
}

// =====================================================================================================================
// 11. Submask enumeration and Gosper's hack (next k-subset in lexicographic-by-value order).
// =====================================================================================================================
#[allow(clippy::manual_isolate_lowest_one)] // `x & x.wrapping_neg()` is spelled out on purpose
fn gosper(x: u64) -> u64 {
    // Next larger integer with the same popcount: ripple the lowest block of ones up by one place, put the leftover ones at the bottom.
    let c = x & x.wrapping_neg();
    let r = x + c;
    (((r ^ x) >> 2) / c) | r
}
fn binom(n: u64, k: u64) -> u64 {
    (0..k).fold(1, |a, i| a * (n - i) / (i + 1))
}

fn section11_subsets() {
    // All submasks of m: 2^popcount(m) of them, strictly decreasing, each a real subset.
    for m in 0u32..1 << 10 {
        let mut subs = Vec::new();
        let mut s = m;
        loop {
            subs.push(s);
            if s == 0 {
                break;
            }
            s = (s - 1) & m;
        }
        assert_eq!(subs.len(), 1 << m.count_ones());
        assert!(subs.windows(2).all(|w| w[0] > w[1]) && subs.iter().all(|s| s & !m == 0));
    }
    // Sum over all masks of 2^popcount(mask) == 3^n: the cost of "for each mask, for each submask".
    assert_eq!(
        (0u32..1 << 10).map(|m| 1u64 << m.count_ones()).sum::<u64>(),
        3u64.pow(10)
    );
    // Gosper: enumerates exactly the k-subsets of n, in increasing numeric order, count = C(n, k).
    for n in 1..=14u64 {
        for k in 1..=n {
            let limit = 1u64 << n;
            let (mut x, mut got) = ((1u64 << k) - 1, Vec::new());
            while x < limit {
                got.push(x);
                x = gosper(x);
            }
            let want: Vec<u64> = (0..limit).filter(|v| v.count_ones() as u64 == k).collect();
            assert_eq!(got, want);
            assert_eq!(got.len() as u64, binom(n, k));
        }
    }
    println!(
        "11. subsets: submask loop and Gosper's hack agree with filters for all n <= 14 (C(14,7) = {})",
        binom(14, 7)
    );
}

fn main() {
    section9_branchless();
    section10_xor();
    section11_subsets();
    println!("all branchless, XOR and subset sections verified");
}
