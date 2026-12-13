//! RECIPE 5354 (bits): bitmask DP (Held-Karp TSP, subset sum with a u128 as the reachable set, the SOS zeta transform) and Gray code, bit reversal and popcount four ways.
//! LEVEL: intermediate
//! Use in: DP interviews, route planners, counting over subsets, low-level code that counts or reverses bits.   Run: cargo run --release --example bit_manipulation_real_world_bitmask_dp_and_popcount
//! COMMON USES: bitmask DP over small sets (TSP, assignment), subset-sum reachability, counting over subsets, Gray-code counters and encoders, FFT bit reversal, popcount in bitmap indexes.
#![allow(dead_code)]
//!
//! WHAT: section 7 uses a mask as the DP state. Held-Karp solves a 12-city tour as dp[visited set][last city], checked against branch and
//! bound. Subset sum keeps every reachable sum as one bit of a u128 and adds a number with one shift and an OR. The SOS zeta transform sums
//! f over every submask of every mask in O(n 2^n). Section 8: Gray code (one bit changes per step), bit reversal three ways (a loop, a byte
//! table, a swap ladder) and popcount four ways (naive, Kernighan, SWAR, `count_ones`), with a printed micro-benchmark that asserts nothing.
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
//! See also: examples/algorithms/heuristics_zoo.rs (Held-Karp TSP as an exact oracle) and examples/algorithms/bit_tricks.rs (the toolbox).
//! Read: https://graphics.stanford.edu/~seander/bithacks.html
//! (Henry S. Warren, Hacker's Delight 2nd ed.; Knuth TAOCP 4A 7.1.3 cited by title only.)
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: in section 8, how much faster is `pop_swar` than `pop_kernighan` on words from `sparse(5)` versus dense words? Change the generator and explain the crossover.
//!   - [M] Make `tsp_held_karp` return the tour, not only its length, and check that the tour's length equals the answer.
//!   - [S] Run `sos_mobius` after `sos_zeta` on random arrays and check that you get the input back.

use std::hint::black_box;
use std::time::Instant;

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
// 7. Bitmask DP: Held-Karp TSP, subset sum with a u128 as the reachable set, sum-over-subsets (SOS) zeta transform.
// =====================================================================================================================
fn tsp_held_karp(d: &[Vec<u32>]) -> u32 {
    let n = d.len();
    const INF: u32 = u32::MAX / 2;
    // dp[mask][j]: cheapest path starting at 0, visiting exactly `mask` (bit 0 always set), ending at j.
    let mut dp = vec![vec![INF; n]; 1 << n];
    dp[1][0] = 0;
    for mask in 1..1usize << n {
        if mask & 1 == 0 {
            continue;
        }
        for last in BitIter(mask as u64) {
            let cur = dp[mask][last as usize];
            if cur >= INF {
                continue;
            }
            for next in 0..n {
                if mask >> next & 1 == 0 {
                    let nm = mask | 1 << next;
                    dp[nm][next] = dp[nm][next].min(cur + d[last as usize][next]);
                }
            }
        }
    }
    (1..n).map(|j| dp[(1 << n) - 1][j] + d[j][0]).min().unwrap()
}
fn tsp_brute(d: &[Vec<u32>]) -> u32 {
    fn rec(d: &[Vec<u32>], cur: usize, left: &mut Vec<usize>, cost: u32, best: &mut u32) {
        if cost >= *best {
            return; // branch and bound: only prunes, never changes the answer
        }
        if left.is_empty() {
            *best = (*best).min(cost + d[cur][0]);
            return;
        }
        for i in 0..left.len() {
            let c = left.swap_remove(i);
            rec(d, c, left, cost + d[cur][c], best);
            left.push(c);
            let last = left.len() - 1;
            left.swap(i, last); // restore the original order
        }
    }
    let mut best = u32::MAX;
    rec(d, 0, &mut (1..d.len()).collect(), 0, &mut best);
    best
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn random_dist(r: &mut Rng, n: usize) -> Vec<Vec<u32>> {
    let mut d = vec![vec![0; n]; n];
    for i in 0..n {
        for j in 0..n {
            if i != j {
                d[i][j] = r.range(1, 100) as u32;
            }
        }
    }
    d
}
/// Reachable subset sums as bits of a u128: sums up to 127. `reach |= reach << x` adds x to every reachable sum at once.
fn subset_sums_bits(xs: &[u32]) -> u128 {
    xs.iter().fold(1u128, |reach, &x| reach | reach << x)
}
fn subset_sums_dp(xs: &[u32], cap: usize) -> Vec<bool> {
    let mut ok = vec![false; cap + 1];
    ok[0] = true;
    for &x in xs {
        for s in (x as usize..=cap).rev() {
            ok[s] |= ok[s - x as usize];
        }
    }
    ok
}
/// f[mask] = sum of g[sub] over all sub subset-of mask, in O(n 2^n) instead of O(3^n).
fn sos_zeta(f: &mut [i64], n: usize) {
    for i in 0..n {
        for mask in 0..1usize << n {
            if mask >> i & 1 == 1 {
                f[mask] += f[mask ^ 1 << i];
            }
        }
    }
}
fn sos_mobius(f: &mut [i64], n: usize) {
    for i in 0..n {
        for mask in 0..1usize << n {
            if mask >> i & 1 == 1 {
                f[mask] -= f[mask ^ 1 << i];
            }
        }
    }
}

#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn section7_dp() {
    let mut r = Rng(0x7511);
    for round in 0..60 {
        let n = 3 + round % 6; // 3..=8
        let d = random_dist(&mut r, n);
        assert_eq!(tsp_held_karp(&d), tsp_brute(&d), "n={n}");
    }
    let t0 = Instant::now();
    let d = random_dist(&mut r, 12);
    let (hk, bf) = (tsp_held_karp(&d), tsp_brute(&d));
    assert_eq!(hk, bf);
    let tsp_time = t0.elapsed();
    for _ in 0..500 {
        let xs: Vec<u32> = (0..r.below(12)).map(|_| r.range(1, 30) as u32).collect();
        let bits = subset_sums_bits(&xs);
        let dp = subset_sums_dp(&xs, 127);
        for s in 0..=127usize {
            // sums above 127 fall off the top of the u128 (shifted out), which is fine: we only ask for s <= 127
            assert_eq!(bits >> s & 1 == 1, dp[s], "sum {s} of {xs:?}");
        }
    }
    for n in [1usize, 4, 8, 10] {
        let g: Vec<i64> = (0..1usize << n).map(|_| r.range(-50, 50)).collect();
        let mut f = g.clone();
        sos_zeta(&mut f, n);
        for mask in 0..1usize << n {
            let mut s = 0;
            let mut sub = mask;
            loop {
                s += g[sub];
                if sub == 0 {
                    break;
                }
                sub = (sub - 1) & mask; // enumerate all submasks, largest first
            }
            assert_eq!(f[mask], s);
        }
        sos_mobius(&mut f, n);
        assert_eq!(f, g, "Mobius inverts zeta");
    }
    println!(
        "7. dp: TSP n=12 optimum {hk} (Held-Karp == branch&bound, {:?}); subset-sum bitset and SOS verified",
        tsp_time
    );
}

// =====================================================================================================================
// 8. Gray code, bit reversal (loop / table / swap ladder), popcount four ways, with a printed micro-benchmark.
// =====================================================================================================================
fn gray(x: u32) -> u32 {
    x ^ x >> 1
}
fn gray_inv(mut g: u32) -> u32 {
    let mut x = 0;
    while g != 0 {
        x ^= g; // x = g ^ g>>1 ^ g>>2 ...: prefix XOR from the top bit down
        g >>= 1;
    }
    x
}
fn rev_loop(mut x: u32) -> u32 {
    let mut out = 0;
    for _ in 0..32 {
        out = out << 1 | x & 1;
        x >>= 1;
    }
    out
}
/// Swap ladder: exchange adjacent bits, then pairs, nibbles, bytes, halves. The 0x5555.. masks select alternating groups.
fn rev_ladder(mut x: u32) -> u32 {
    x = (x >> 1 & 0x5555_5555) | (x & 0x5555_5555) << 1;
    x = (x >> 2 & 0x3333_3333) | (x & 0x3333_3333) << 2;
    x = (x >> 4 & 0x0F0F_0F0F) | (x & 0x0F0F_0F0F) << 4;
    x.swap_bytes() // the last two ladder rungs are exactly a byte swap
}
#[allow(clippy::needless_range_loop)] // the index is also the value being reversed
fn byte_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    for i in 0..256 {
        t[i] = (i as u8).reverse_bits();
    }
    t
}
fn rev_table(x: u32, t: &[u8; 256]) -> u32 {
    (t[(x & 0xFF) as usize] as u32) << 24
        | (t[(x >> 8 & 0xFF) as usize] as u32) << 16
        | (t[(x >> 16 & 0xFF) as usize] as u32) << 8
        | t[(x >> 24) as usize] as u32
}
fn pop_naive(mut x: u64) -> u32 {
    let mut c = 0;
    while x != 0 {
        c += (x & 1) as u32;
        x >>= 1;
    }
    c
}
fn pop_kernighan(mut x: u64) -> u32 {
    let mut c = 0;
    while x != 0 {
        x &= x - 1;
        c += 1;
    }
    c
}
fn pop_swar(mut x: u64) -> u32 {
    x -= x >> 1 & 0x5555_5555_5555_5555;
    x = (x & 0x3333_3333_3333_3333) + (x >> 2 & 0x3333_3333_3333_3333);
    x = (x + (x >> 4)) & 0x0F0F_0F0F_0F0F_0F0F;
    (x.wrapping_mul(0x0101_0101_0101_0101) >> 56) as u32
}

fn section8_gray_rev_pop() {
    // Gray code: exhaustive over u16: neighbours differ in one bit, cyclic, and invertible. Real use: rotary encoders, Karnaugh maps, hypercube walks.
    for x in 0..=u16::MAX as u32 {
        assert_eq!(gray_inv(gray(x)), x);
        assert_eq!((gray(x) ^ gray(x + 1)).count_ones(), 1);
    }
    assert_eq!(
        (gray(0xFFFF) ^ gray(0)).count_ones(),
        1,
        "the 16-bit Gray cycle closes"
    );
    assert_eq!(
        (0..8).map(gray).collect::<Vec<_>>(),
        [0, 1, 3, 2, 6, 7, 5, 4]
    );
    let table = byte_table();
    let mut r = Rng(0x6A4);
    let mut words: Vec<u64> = (0..1 << 16).map(|_| r.next()).collect();
    for x in 0..=u16::MAX as u32 {
        assert_eq!(rev_loop(x), x.reverse_bits());
        assert_eq!(rev_ladder(x), x.reverse_bits());
        assert_eq!(rev_table(x, &table), x.reverse_bits());
    }
    for &w in &words[..5000] {
        let x = w as u32;
        assert_eq!(
            (rev_loop(x), rev_ladder(x), rev_table(x, &table)),
            (x.reverse_bits(), x.reverse_bits(), x.reverse_bits())
        );
    }
    words.extend([0, 1, u64::MAX, 1 << 63]);
    for &w in &words {
        let c = w.count_ones();
        assert_eq!((pop_naive(w), pop_kernighan(w), pop_swar(w)), (c, c, c));
    }
    // Timing: printed only. black_box stops the optimiser from folding the loops.
    let words = black_box(words);
    let mut line = String::new();
    for (name, f) in [
        ("naive", pop_naive as fn(u64) -> u32),
        ("kernighan", pop_kernighan),
        ("swar", pop_swar),
        ("count_ones", |x: u64| x.count_ones()),
    ] {
        // Best of 5 repetitions (min filters scheduler noise). LLVM may recognise Kernighan/SWAR as `ctpop` and emit the same code as count_ones.
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t0 = Instant::now();
            let mut s = 0u64;
            for &w in &words {
                s += f(black_box(w)) as u64;
            }
            black_box(s);
            best = best.min(t0.elapsed().as_nanos() as f64 / words.len() as f64);
        }
        line += &format!("{name} {best:.2} ns/op  ");
    }
    println!(
        "8. gray/reverse/popcount verified. popcount timing (machine-dependent, random words): {line}"
    );
}

fn main() {
    section7_dp();
    section8_gray_rev_pop();
    println!("all bitmask-DP and popcount sections verified");
}
