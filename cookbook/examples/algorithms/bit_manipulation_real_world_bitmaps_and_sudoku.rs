//! RECIPE 5356 (bits): bitmap indexes (word-parallel AND/OR/ANDNOT), a Bloom filter, a sampled rank/select bitvector, and Sudoku solved with candidate bitmasks.
//! LEVEL: intermediate
//! Use in: databases and search engines, caches, succinct data structures, constraint solvers.   Run: cargo run --release --example bit_manipulation_real_world_bitmaps_and_sudoku
//! COMMON USES: bitmap indexes in analytics databases, Bloom filters in front of disk lookups (LSM trees), rank/select in succinct structures, Sudoku and exact-cover solvers.
#![allow(dead_code)]
//!
//! WHAT: section 12. A bitmap index keeps one bit per row for each value, so a query is AND, OR and ANDNOT over whole words, checked against
//! a row-by-row filter. A Bloom filter answers "maybe present" with k hashed bits, and its measured false-positive rate is printed next to
//! the theory. Rank (how many ones before i) and select (where is the j-th one) use counts sampled every few words. Section 13 solves Sudoku
//! with one 9-bit candidate mask per row, column and box, always trying the cell with the fewest candidates first.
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
//! See also: examples/data_structures/bitset_rank_select_roaring.rs (the full rank/select and Roaring story; section 12 is the 40-line version).
//! Read: https://graphics.stanford.edu/~seander/bithacks.html
//!
//! TRY NEXT:
//!   - [S] Size the Bloom filter for a 0.1% false-positive rate with the textbook formulas, and check the measured rate.
//!   - [M] Add a `select` that scans with `count_ones` per word, then one that samples positions, and compare them with the oracle.
//!   - [M] Remove the fewest-candidates rule from the Sudoku solver and count the nodes it visits on the classic puzzle, with and without it.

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
// 12. Bitmap index (word-parallel AND/OR/ANDNOT), Bloom filter, and a sampled rank/select bitvector.
// =====================================================================================================================
#[derive(Clone, PartialEq, Debug)]
struct Bitmap {
    w: Vec<u64>,
    n: usize,
}
impl Bitmap {
    fn new(n: usize) -> Self {
        Bitmap {
            w: vec![0; n.div_ceil(64)],
            n,
        }
    }
    fn set(&mut self, i: usize) {
        self.w[i / 64] |= 1 << (i % 64);
    }
    fn get(&self, i: usize) -> bool {
        self.w[i / 64] >> (i % 64) & 1 == 1
    }
    fn and(&self, o: &Bitmap) -> Bitmap {
        Bitmap {
            w: self.w.iter().zip(&o.w).map(|(a, b)| a & b).collect(),
            n: self.n,
        }
    }
    fn or(&self, o: &Bitmap) -> Bitmap {
        Bitmap {
            w: self.w.iter().zip(&o.w).map(|(a, b)| a | b).collect(),
            n: self.n,
        }
    }
    fn and_not(&self, o: &Bitmap) -> Bitmap {
        Bitmap {
            w: self.w.iter().zip(&o.w).map(|(a, b)| a & !b).collect(),
            n: self.n,
        }
    }
    fn count(&self) -> usize {
        self.w.iter().map(|x| x.count_ones() as usize).sum()
    }
    fn rows(&self) -> Vec<usize> {
        self.w
            .iter()
            .enumerate()
            .flat_map(|(i, &x)| BitIter(x).map(move |b| i * 64 + b as usize))
            .collect()
    }
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}
struct Bloom {
    bits: Vec<u64>,
    m: u64,
    k: u32,
}
impl Bloom {
    fn new(m: u64, k: u32) -> Self {
        Bloom {
            bits: vec![0; m.div_ceil(64) as usize],
            m,
            k,
        }
    }
    /// Kirsch-Mitzenmacher double hashing: k probe positions from two hashes, h1 + i*h2, with no loss in asymptotic false-positive rate.
    fn probes(&self, key: u64) -> impl Iterator<Item = u64> + use<> {
        let (h1, h2, m, k) = (
            splitmix(key),
            splitmix(key ^ 0xDEAD_BEEF) | 1,
            self.m,
            self.k,
        );
        (0..k as u64).map(move |i| h1.wrapping_add(i.wrapping_mul(h2)) % m)
    }
    fn insert(&mut self, key: u64) {
        for p in self.probes(key) {
            self.bits[(p / 64) as usize] |= 1 << (p % 64);
        }
    }
    fn maybe_contains(&self, key: u64) -> bool {
        self.probes(key)
            .all(|p| self.bits[(p / 64) as usize] >> (p % 64) & 1 == 1)
    }
}

/// Rank/select with a cumulative count sampled every 4 words: rank scans at most 3 words, select binary-searches the samples then scans.
struct RankSelect {
    words: Vec<u64>,
    samples: Vec<u32>, // samples[b] = ones in words[..4*b]
}
impl RankSelect {
    fn new(words: Vec<u64>) -> Self {
        let mut samples = Vec::new();
        let mut total = 0;
        for (i, w) in words.iter().enumerate() {
            if i % 4 == 0 {
                samples.push(total);
            }
            total += w.count_ones();
        }
        RankSelect { words, samples }
    }
    /// Number of ones strictly below position i.
    fn rank(&self, i: usize) -> u32 {
        let (wi, b) = (i / 64, i % 64);
        let start = wi / 4 * 4;
        let mut c = self.samples[wi / 4]
            + self.words[start..wi]
                .iter()
                .map(|w| w.count_ones())
                .sum::<u32>();
        if b > 0 {
            c += (self.words[wi] & ((1u64 << b) - 1)).count_ones(); // b in 1..=63, so the shift is safe
        }
        c
    }
    /// Position of the k-th one (0-based).
    fn select(&self, k: u32) -> Option<usize> {
        let blk = self.samples.partition_point(|&s| s <= k).checked_sub(1)?;
        let mut left = k - self.samples[blk];
        for wi in blk * 4..(blk * 4 + 4).min(self.words.len()) {
            let c = self.words[wi].count_ones();
            if left < c {
                let mut w = self.words[wi];
                for _ in 0..left {
                    w &= w - 1; // drop the lowest `left` ones; the next one is the answer
                }
                return Some(wi * 64 + w.trailing_zeros() as usize);
            }
            left -= c;
        }
        None
    }
}

fn section12_bitmaps() {
    let mut r = Rng(0xB17A);
    // Bitmap index over 5000 rows: country in 0..4, plan in 0..3, active flag. Query = AND/OR/ANDNOT of column bitmaps.
    let n = 5000;
    let rows: Vec<(u8, u8, bool)> = (0..n)
        .map(|_| (r.below(4) as u8, r.below(3) as u8, r.below(5) < 2))
        .collect();
    let mut by_country = vec![Bitmap::new(n); 4];
    let mut by_plan = vec![Bitmap::new(n); 3];
    let mut active = Bitmap::new(n);
    for (i, &(c, p, a)) in rows.iter().enumerate() {
        by_country[c as usize].set(i);
        by_plan[p as usize].set(i);
        if a {
            active.set(i);
        }
    }
    // country == 2 AND (plan == 1 OR plan == 2) AND NOT active
    let q = by_country[2]
        .and(&by_plan[1].or(&by_plan[2]))
        .and_not(&active);
    let scan: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|&(_, &(c, p, a))| c == 2 && (p == 1 || p == 2) && !a)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(q.rows(), scan);
    assert_eq!(q.count(), scan.len());
    assert!(scan.iter().all(|&i| q.get(i)));
    // Bloom filter: never a false negative; false-positive rate near (1 - e^{-kn/m})^k.
    let (m, k, items) = (80_000u64, 6u32, 8_000u64);
    let mut bf = Bloom::new(m, k);
    (0..items).for_each(|i| bf.insert(i * 7919));
    assert!((0..items).all(|i| bf.maybe_contains(i * 7919)));
    let trials = 200_000u64;
    let fp = (0..trials)
        .filter(|&i| bf.maybe_contains(1 << 40 | i))
        .count() as f64
        / trials as f64;
    let theory = (1.0 - (-(k as f64) * items as f64 / m as f64).exp()).powi(k as i32);
    assert!(fp < theory * 2.0 + 0.001, "fp {fp} vs theory {theory}");
    // Rank/select vs naive scans on sparse and dense words, awkward lengths.
    for k_sparse in [1u32, 3] {
        for nwords in [1usize, 3, 4, 5, 17, 64] {
            let words: Vec<u64> = (0..nwords).map(|_| r.sparse(k_sparse)).collect();
            let rs = RankSelect::new(words.clone());
            let ones: Vec<usize> = words
                .iter()
                .enumerate()
                .flat_map(|(i, &w)| BitIter(w).map(move |b| i * 64 + b as usize))
                .collect();
            for i in 0..nwords * 64 {
                assert_eq!(rs.rank(i) as usize, ones.iter().filter(|&&p| p < i).count());
            }
            for (kth, &pos) in ones.iter().enumerate() {
                assert_eq!(rs.select(kth as u32), Some(pos));
            }
            assert_eq!(rs.select(ones.len() as u32), None);
        }
    }
    println!(
        "12. bitmaps: index query matched {} rows; Bloom fp {fp:.5} (theory {theory:.5}); rank/select verified",
        scan.len()
    );
}

// =====================================================================================================================
// 13. Sudoku with candidate bitmasks: row/col/box masks of 9 bits, pick the cell with fewest candidates (MRV), backtrack.
// =====================================================================================================================
struct Sudoku {
    grid: [u8; 81],
    row: [u16; 9],
    col: [u16; 9],
    boxm: [u16; 9],
}
impl Sudoku {
    fn parse(s: &str) -> Sudoku {
        let mut sd = Sudoku {
            grid: [0; 81],
            row: [0; 9],
            col: [0; 9],
            boxm: [0; 9],
        };
        for (i, c) in s.bytes().enumerate() {
            if c != b'0' && c != b'.' {
                assert!(sd.place(i, c - b'0'), "contradictory puzzle");
            }
        }
        sd
    }
    fn unit(i: usize) -> (usize, usize, usize) {
        (i / 9, i % 9, i / 27 * 3 + i % 9 / 3)
    }
    fn candidates(&self, i: usize) -> u16 {
        let (r, c, b) = Self::unit(i);
        !(self.row[r] | self.col[c] | self.boxm[b]) & 0x1FF // bit d-1 set = digit d is still possible
    }
    fn place(&mut self, i: usize, d: u8) -> bool {
        if self.candidates(i) >> (d - 1) & 1 == 0 {
            return false;
        }
        let (r, c, b) = Self::unit(i);
        let bit = 1u16 << (d - 1);
        self.grid[i] = d;
        self.row[r] |= bit;
        self.col[c] |= bit;
        self.boxm[b] |= bit;
        true
    }
    fn unplace(&mut self, i: usize) {
        let (r, c, b) = Self::unit(i);
        let bit = 1u16 << (self.grid[i] - 1);
        self.row[r] ^= bit;
        self.col[c] ^= bit;
        self.boxm[b] ^= bit;
        self.grid[i] = 0;
    }
    /// Counts solutions up to `limit` (limit 2 proves uniqueness) and records the first one.
    fn solve(&mut self, limit: usize, first: &mut Option<[u8; 81]>) -> usize {
        // MRV: the empty cell with the fewest candidates; popcount is the heuristic, zero candidates means dead end.
        let best = (0..81)
            .filter(|&i| self.grid[i] == 0)
            .min_by_key(|&i| self.candidates(i).count_ones());
        let Some(i) = best else {
            first.get_or_insert(self.grid);
            return 1;
        };
        let mut found = 0;
        for bit in BitIter(self.candidates(i) as u64) {
            self.place(i, bit as u8 + 1);
            found += self.solve(limit - found, first);
            self.unplace(i);
            if found >= limit {
                break;
            }
        }
        found
    }
    fn is_valid_solution(g: &[u8; 81]) -> bool {
        let full = 0x1FFu16;
        (0..9).all(|k| {
            let row = (0..9).fold(0u16, |a, c| a | 1 << (g[k * 9 + c].wrapping_sub(1)));
            let col = (0..9).fold(0u16, |a, r| a | 1 << (g[r * 9 + k].wrapping_sub(1)));
            let bx = (0..9).fold(0u16, |a, j| {
                a | 1 << (g[(k / 3 * 3 + j / 3) * 9 + k % 3 * 3 + j % 3].wrapping_sub(1))
            });
            row == full && col == full && bx == full
        })
    }
}

fn section13_sudoku() {
    let puzzle =
        "530070000600195000098000060800060003400803001700020006060000280000419005000080079";
    let solution =
        "534678912672195348198342567859761423426853791713924856961537284287419635345286179";
    let mut sd = Sudoku::parse(puzzle);
    let mut first = None;
    let t0 = Instant::now();
    assert_eq!(sd.solve(2, &mut first), 1, "puzzle has a unique solution");
    let g = first.unwrap();
    assert_eq!(
        g.iter().map(|d| (b'0' + d) as char).collect::<String>(),
        solution
    );
    assert!(Sudoku::is_valid_solution(&g));
    // Oracle by construction: blank random cells of a valid solution; every solver result must be a valid grid consistent with the givens.
    let mut r = Rng(0x5D0C);
    let base: Vec<u8> = solution.bytes().map(|c| c - b'0').collect();
    let mut solved = 0;
    for _ in 0..40 {
        let mut p = base.clone();
        for _ in 0..45 {
            p[r.below(81) as usize] = 0;
        }
        let text: String = p.iter().map(|d| (b'0' + d) as char).collect();
        let mut s = Sudoku::parse(&text);
        let mut f = None;
        assert!(s.solve(1, &mut f) >= 1);
        let g = f.unwrap();
        assert!(Sudoku::is_valid_solution(&g));
        assert!((0..81).all(|i| p[i] == 0 || p[i] == g[i]));
        solved += 1;
    }
    // An unsolvable puzzle: two 5s in one row cannot be placed.
    let mut bad = Sudoku::parse(
        "500000000000000000000000000000000000000000000000000000000000000000000000000000000",
    );
    assert!(!bad.place(1, 5));
    println!(
        "13. sudoku: classic puzzle solved uniquely in {:?}; {solved} random blanked grids re-solved validly",
        t0.elapsed()
    );
}

fn main() {
    section12_bitmaps();
    section13_sudoku();
    println!("all bitmap, Bloom and Sudoku sections verified");
}
