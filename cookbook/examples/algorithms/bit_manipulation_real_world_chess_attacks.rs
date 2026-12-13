//! RECIPE 5352 (bits): chess bitboards, part one: knight, king and pawn attacks by shifts and file masks, sliders by Hyperbola Quintessence and by magic bitboards.
//! LEVEL: intermediate
//! Use in: game engines, board and grid games, any problem that moves sets of cells at once.   Run: cargo run --release --example bit_manipulation_real_world_chess_attacks
//! COMMON USES: chess and Go engines (bitboards), grid games and cellular automata, set-at-a-time moves on 8x8 or 64-cell boards.
#![allow(dead_code)]
//!
//! WHAT: one u64 holds a set of squares (a1 = bit 0, h8 = bit 63). Knight and king attacks are a few shifts, and file masks stop the
//! shifts from wrapping round the board edge. Sliding pieces (rook, bishop) stop at the first blocker. Hyperbola Quintessence finds that
//! blocker with one subtraction, and magic bitboards with one multiply into a table. Every attack set is checked against an oracle that
//! walks coordinates with bounds checks. Part two, bit_manipulation_real_world_chess_perft.rs, builds a move generator on these sets.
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
//! See also: bit_manipulation_real_world_chess_perft.rs (part two) and examples/algorithms/bit_tricks.rs (the toolbox).
//! Read: https://www.chessprogramming.org/Bitboards  https://www.chessprogramming.org/Hyperbola_Quintessence
//! https://www.chessprogramming.org/Magic_Bitboards
//!
//! TRY NEXT:
//!   - [S] Drop the "high byte well mixed" quick reject in `find_magic` and measure how much longer the magic search takes.
//!   - [M] Search for magics with FEWER index bits than the mask (one bit less for some squares) and see which squares still find one.
//!   - [M] Time `Lines::rook` against `Magic::attacks` on random occupancies. Which wins on your machine, and why might the answer change in an engine?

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
// 6. Chess bitboards, part one: attack sets. Square index = rank*8 + file, a1 = 0, h8 = 63; one u64 per piece type.
//    Attack tables for knights/kings via shifts + file masks; sliders via Hyperbola Quintessence (no tables) and Magic bitboards (tables),
//    each checked against a coordinate or ray-walking oracle. Part two, bit_manipulation_real_world_chess_perft.rs, builds a move
//    generator on these sets and verifies it end to end with perft.
// =====================================================================================================================

const FILE_A: u64 = 0x0101_0101_0101_0101;
const FILE_B: u64 = FILE_A << 1;
const FILE_G: u64 = FILE_A << 6;
const FILE_H: u64 = FILE_A << 7;
const RANK_1: u64 = 0xFF;
const RANK_8: u64 = 0xFF << 56;

fn knight_attacks(b: u64) -> u64 {
    // Shift by 1 or 2 files first (masking the wrap-around), then by 2 or 1 ranks (<<16 / <<8). The file masks are the whole trick.
    let l1 = (b >> 1) & !FILE_H;
    let l2 = (b >> 2) & !(FILE_G | FILE_H);
    let r1 = (b << 1) & !FILE_A;
    let r2 = (b << 2) & !(FILE_A | FILE_B);
    let (h1, h2) = (l1 | r1, l2 | r2);
    (h1 << 16) | (h1 >> 16) | (h2 << 8) | (h2 >> 8)
}
fn king_attacks(b: u64) -> u64 {
    let sides = ((b << 1) & !FILE_A) | ((b >> 1) & !FILE_H);
    let row = b | sides;
    (row << 8) | (row >> 8) | sides
}
fn pawn_attacks(white: bool, b: u64) -> u64 {
    if white {
        ((b << 7) & !FILE_H) | ((b << 9) & !FILE_A)
    } else {
        ((b >> 7) & !FILE_A) | ((b >> 9) & !FILE_H)
    }
}
/// Oracle: coordinates and bounds checks, no bit tricks.
fn step_targets(sq: u32, deltas: &[(i32, i32)]) -> u64 {
    let (r, f) = ((sq / 8) as i32, (sq % 8) as i32);
    deltas
        .iter()
        .filter(|(dr, df)| (0..8).contains(&(r + dr)) && (0..8).contains(&(f + df)))
        .fold(0, |a, (dr, df)| a | 1u64 << ((r + dr) * 8 + f + df))
}
const KNIGHT_D: [(i32, i32); 8] = [
    (1, 2),
    (2, 1),
    (-1, 2),
    (-2, 1),
    (1, -2),
    (2, -1),
    (-1, -2),
    (-2, -1),
];
const KING_D: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
const ROOK_D: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_D: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

/// Oracle for sliding pieces: walk each ray until the first blocker (inclusive).
fn slow_slider(sq: u32, occ: u64, dirs: &[(i32, i32)]) -> u64 {
    let mut out = 0;
    for &(dr, df) in dirs {
        let (mut r, mut f) = ((sq / 8) as i32 + dr, (sq % 8) as i32 + df);
        while (0..8).contains(&r) && (0..8).contains(&f) {
            let bit = 1u64 << (r * 8 + f);
            out |= bit;
            if occ & bit != 0 {
                break;
            }
            r += dr;
            f += df;
        }
    }
    out
}

/// Hyperbola Quintessence: attacks along ONE line (mask excludes the slider) from the subtraction o - 2s, which ripples a borrow up to the first blocker
/// and flips everything between; the same on the bit-reversed board covers the other direction. XOR joins the two and the mask trims the rest.
fn line_attacks(occ: u64, sq: u32, line: u64) -> u64 {
    let s = 1u64 << sq;
    let o = occ & line;
    let fwd = o.wrapping_sub(s.wrapping_mul(2));
    let rev = o
        .reverse_bits()
        .wrapping_sub(s.reverse_bits().wrapping_mul(2));
    (fwd ^ rev.reverse_bits()) & line
}
struct Lines {
    rank: [u64; 64],
    file: [u64; 64],
    diag: [u64; 64],
    anti: [u64; 64],
}
fn line_mask(sq: u32, dr: i32, df: i32) -> u64 {
    slow_slider(sq, 0, &[(dr, df), (-dr, -df)])
}
impl Lines {
    fn new() -> Self {
        let mut l = Lines {
            rank: [0; 64],
            file: [0; 64],
            diag: [0; 64],
            anti: [0; 64],
        };
        for sq in 0..64 {
            l.rank[sq as usize] = line_mask(sq, 0, 1);
            l.file[sq as usize] = line_mask(sq, 1, 0);
            l.diag[sq as usize] = line_mask(sq, 1, 1);
            l.anti[sq as usize] = line_mask(sq, 1, -1);
        }
        l
    }
    fn rook(&self, sq: u32, occ: u64) -> u64 {
        line_attacks(occ, sq, self.file[sq as usize])
            | line_attacks(occ, sq, self.rank[sq as usize])
    }
    fn bishop(&self, sq: u32, occ: u64) -> u64 {
        line_attacks(occ, sq, self.diag[sq as usize])
            | line_attacks(occ, sq, self.anti[sq as usize])
    }
}

/// Magic bitboards: for each square keep the "relevant occupancy" mask (ray squares minus board edges, since an edge square never blocks anything further).
/// A multiplier ("magic") hashes every possible subset of that mask to a distinct-enough table index: index = ((occ & mask) * magic) >> (64 - bits).
/// Constructive collisions are allowed when the attack sets are equal. We search for magics with sparse random candidates, as everyone does.
struct Magic {
    mask: u64,
    magic: u64,
    shift: u32,
    table: Vec<u64>,
}
fn relevant_mask(sq: u32, dirs: &[(i32, i32)]) -> u64 {
    let (r0, f0) = ((sq / 8) as i32, (sq % 8) as i32);
    let mut m = 0;
    for &(dr, df) in dirs {
        let (mut r, mut f) = (r0 + dr, f0 + df);
        // Stop one square early: the last square on a ray is an edge in that direction.
        while (0..8).contains(&(r + dr)) && (0..8).contains(&(f + df)) {
            m |= 1u64 << (r * 8 + f);
            r += dr;
            f += df;
        }
    }
    m
}
fn find_magic(sq: u32, dirs: &[(i32, i32)], rng: &mut Rng) -> Magic {
    let mask = relevant_mask(sq, dirs);
    let bits = mask.count_ones();
    // Enumerate all subsets of the mask (carry-rippler: sub = (sub - mask) & mask visits every submask) with their true attacks.
    let mut subsets = Vec::new();
    let mut sub = 0u64;
    loop {
        subsets.push((sub, slow_slider(sq, sub, dirs)));
        sub = sub.wrapping_sub(mask) & mask;
        if sub == 0 {
            break;
        }
    }
    let mut table = vec![0u64; 1 << bits];
    let mut stamp = vec![0u32; 1 << bits];
    for attempt in 1u32.. {
        let magic = rng.sparse(3);
        if (mask.wrapping_mul(magic) >> 56).count_ones() < 6 {
            continue; // classic quick reject: the high byte should be well mixed
        }
        let ok = subsets.iter().all(|&(occ, att)| {
            let i = (occ.wrapping_mul(magic) >> (64 - bits)) as usize;
            if stamp[i] != attempt {
                stamp[i] = attempt;
                table[i] = att;
                true
            } else {
                table[i] == att
            }
        });
        if ok {
            return Magic {
                mask,
                magic,
                shift: 64 - bits,
                table,
            };
        }
    }
    unreachable!()
}
impl Magic {
    fn attacks(&self, occ: u64) -> u64 {
        self.table[((occ & self.mask).wrapping_mul(self.magic) >> self.shift) as usize]
    }
}

struct Tables {
    knight: [u64; 64],
    king: [u64; 64],
    lines: Lines,
}
impl Tables {
    fn new() -> Self {
        let mut t = Tables {
            knight: [0; 64],
            king: [0; 64],
            lines: Lines::new(),
        };
        for sq in 0..64 {
            t.knight[sq] = knight_attacks(1 << sq);
            t.king[sq] = king_attacks(1 << sq);
        }
        t
    }
}

fn section6_chess_attacks() {
    let t = Tables::new();
    // Tables vs coordinate oracle on all squares, and full-board shift versions on multi-bit sets.
    for sq in 0..64u32 {
        assert_eq!(t.knight[sq as usize], step_targets(sq, &KNIGHT_D));
        assert_eq!(t.king[sq as usize], step_targets(sq, &KING_D));
        assert_eq!(
            pawn_attacks(true, 1 << sq),
            step_targets(sq, &[(1, 1), (1, -1)])
        );
        assert_eq!(
            pawn_attacks(false, 1 << sq),
            step_targets(sq, &[(-1, 1), (-1, -1)])
        );
    }
    let mut r = Rng(0xC4E55);
    for _ in 0..2000 {
        let b = r.sparse(3);
        let union_k = BitIter(b).fold(0, |a, s| a | t.knight[s as usize]);
        assert_eq!(
            knight_attacks(b),
            union_k,
            "set-wise attacks equal per-square union"
        );
    }
    assert_eq!(t.knight[0].count_ones(), 2);
    assert_eq!(t.king[27].count_ones(), 8);
    // Sliders: Hyperbola Quintessence vs ray walking on random occupancies; then magic bitboards vs the same oracle.
    let t0 = Instant::now();
    let rook_magics: Vec<Magic> = (0..64).map(|sq| find_magic(sq, &ROOK_D, &mut r)).collect();
    let bishop_magics: Vec<Magic> = (0..64)
        .map(|sq| find_magic(sq, &BISHOP_D, &mut r))
        .collect();
    let magic_time = t0.elapsed();
    let mut checked = 0;
    for _ in 0..4000 {
        let k = 1 + r.below(3) as u32;
        let occ = r.sparse(k);
        for sq in 0..64u32 {
            let (sr, sb) = (
                slow_slider(sq, occ, &ROOK_D),
                slow_slider(sq, occ, &BISHOP_D),
            );
            assert_eq!(
                t.lines.rook(sq, occ),
                sr,
                "hyperbola rook sq {sq} occ {occ:#x}"
            );
            assert_eq!(t.lines.bishop(sq, occ), sb, "hyperbola bishop sq {sq}");
            assert_eq!(rook_magics[sq as usize].attacks(occ), sr);
            assert_eq!(bishop_magics[sq as usize].attacks(occ), sb);
            checked += 1;
        }
    }
    let table_bytes: usize = rook_magics
        .iter()
        .chain(&bishop_magics)
        .map(|m| m.table.len() * 8)
        .sum();
    println!(
        "6. chess: {checked} slider probes agree; magic tables {} KiB built in {:?}",
        table_bytes / 1024,
        magic_time
    );
}

fn main() {
    section6_chess_attacks();
    println!("all chess attack-set sections verified");
}
