//! RECIPE 5353 (bits): chess bitboards, part two: a pseudo-legal move generator (en passant, promotions, pins by make-and-test) verified end to end with perft.
//! LEVEL: intermediate
//! Use in: game engines, search trees, any generator you can check by counting what it produces.   Run: cargo run --release --example bit_manipulation_real_world_chess_perft
//! COMMON USES: chess and Go engines (move generation, perft as the test), counting a search tree to test a generator.
#![allow(dead_code)]
//!
//! WHAT: a `Position` is six u64 sets (one per piece kind) and two colour sets. The generator makes every pseudo-legal move from them, and
//! a move that leaves our own king attacked is dropped after it is made: that one test handles pins, check evasion and a king walking into
//! attack. PERFT counts the leaf nodes of the move tree to a depth, and the published counts for the start position and "position 3" (en
//! passant, promotions and pins) check the whole generator at once. There is no castling. The attack sets come from part one,
//! bit_manipulation_real_world_chess_attacks.rs, copied here so this file runs on its own.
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
//! See also: bit_manipulation_real_world_chess_attacks.rs (part one, the attack sets and their oracles).
//! Read: https://www.chessprogramming.org/Bitboards  https://www.chessprogramming.org/Perft_Results
//!
//! TRY NEXT:
//!   - [M] Add castling to `Position::pseudo_moves` (track rights in `Position`, forbid passing through attacked squares) and extend section 6 to assert the published depth-5 start perft of 4,865,609.
//!   - [S] Print a "divide" (the perft count under each first move) for position 3 at depth 3; this is how engine authors find a bug.
//!   - [M] Replace make-and-test with a pin mask computed before move generation, and keep every perft count the same.

use std::time::Instant;

// =====================================================================================================================
// Plumbing: seeded xorshift.
// =====================================================================================================================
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
// 6. Chess bitboards, part two: a move generator and perft. Square index = rank*8 + file, a1 = 0, h8 = 63; one u64 per piece type.
//    The attack sets come first. They are copied from part one, bit_manipulation_real_world_chess_attacks.rs, which checks each
//    against a coordinate or ray-walking oracle (and adds magic bitboards). Sliders here use Hyperbola Quintessence (no tables).
//    Perft counts verify the whole move generator end to end against published values.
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Move {
    from: u8,
    to: u8,
    piece: u8,
    promo: u8, // 0 = none, else piece index
    ep: bool,
}
const PAWN: usize = 0;
const KNIGHT: usize = 1;
const BISHOP: usize = 2;
const ROOK: usize = 3;
const QUEEN: usize = 4;
const KING: usize = 5;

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
#[derive(Clone, Copy)]
struct Position {
    piece: [u64; 6],
    color: [u64; 2], // 0 = white, 1 = black
    side: usize,
    ep: Option<u8>,
}
impl Position {
    /// Minimal FEN: placement, side to move, (castling ignored: this generator has no castling), en passant square.
    fn from_fen(fen: &str) -> Position {
        let mut p = Position {
            piece: [0; 6],
            color: [0; 2],
            side: 0,
            ep: None,
        };
        let mut parts = fen.split_whitespace();
        for (i, row) in parts.next().unwrap().split('/').enumerate() {
            let rank = 7 - i;
            let mut file = 0;
            for c in row.chars() {
                if let Some(d) = c.to_digit(10) {
                    file += d as usize;
                    continue;
                }
                let kind = "pnbrqk".find(c.to_ascii_lowercase()).unwrap();
                let bit = 1u64 << (rank * 8 + file);
                p.piece[kind] |= bit;
                p.color[c.is_ascii_lowercase() as usize] |= bit;
                file += 1;
            }
        }
        p.side = (parts.next() == Some("b")) as usize;
        parts.next(); // castling field, ignored
        if let Some(e) = parts.next().filter(|e| *e != "-") {
            let b = e.as_bytes();
            p.ep = Some((b[1] - b'1') * 8 + (b[0] - b'a'));
        }
        p
    }
    fn occ(&self) -> u64 {
        self.color[0] | self.color[1]
    }
    fn attacked(&self, t: &Tables, sq: u32, by: usize) -> bool {
        let occ = self.occ();
        let theirs = |k: usize| self.piece[k] & self.color[by];
        // Pawn trick: squares from which a pawn of the OTHER colour would hit `sq` are exactly the squares an `by` pawn would attack it from.
        pawn_attacks(by == 1, 1u64 << sq) & theirs(PAWN) != 0
            || t.knight[sq as usize] & theirs(KNIGHT) != 0
            || t.king[sq as usize] & theirs(KING) != 0
            || t.lines.rook(sq, occ) & (theirs(ROOK) | theirs(QUEEN)) != 0
            || t.lines.bishop(sq, occ) & (theirs(BISHOP) | theirs(QUEEN)) != 0
    }
    fn in_check(&self, t: &Tables, side: usize) -> bool {
        let k = (self.piece[KING] & self.color[side]).trailing_zeros();
        self.attacked(t, k, side ^ 1)
    }
    fn piece_on(&self, sq: u32) -> Option<usize> {
        (0..6).find(|&k| self.piece[k] >> sq & 1 == 1)
    }
    fn pseudo_moves(&self, t: &Tables, out: &mut Vec<Move>) {
        let (me, them) = (self.side, self.side ^ 1);
        let (own, enemy, occ) = (self.color[me], self.color[them], self.occ());
        let push = |out: &mut Vec<Move>, from: u32, to: u32, piece: usize| {
            out.push(Move {
                from: from as u8,
                to: to as u8,
                piece: piece as u8,
                promo: 0,
                ep: false,
            })
        };
        for kind in [KNIGHT, BISHOP, ROOK, QUEEN, KING] {
            for from in BitIter(self.piece[kind] & own) {
                let targets = match kind {
                    KNIGHT => t.knight[from as usize],
                    KING => t.king[from as usize],
                    BISHOP => t.lines.bishop(from, occ),
                    ROOK => t.lines.rook(from, occ),
                    _ => t.lines.bishop(from, occ) | t.lines.rook(from, occ),
                } & !own;
                for to in BitIter(targets) {
                    push(out, from, to, kind);
                }
            }
        }
        let (fwd, start_rank, last_rank): (i32, u32, u64) = if me == 0 {
            (8, 1, RANK_8)
        } else {
            (-8, 6, RANK_1)
        };
        for from in BitIter(self.piece[PAWN] & own) {
            let one = (from as i32 + fwd) as u32;
            let mut dests: Vec<(u32, bool)> = Vec::new(); // (square, is_ep)
            if occ >> one & 1 == 0 {
                dests.push((one, false));
                let two = (from as i32 + 2 * fwd) as u32;
                if from / 8 == start_rank && occ >> two & 1 == 0 {
                    dests.push((two, false));
                }
            }
            for to in BitIter(pawn_attacks(me == 0, 1 << from) & enemy) {
                dests.push((to, false));
            }
            if let Some(e) = self.ep
                && pawn_attacks(me == 0, 1 << from) >> e & 1 == 1
            {
                dests.push((e as u32, true));
            }
            for (to, ep) in dests {
                if last_rank >> to & 1 == 1 {
                    for promo in [KNIGHT, BISHOP, ROOK, QUEEN] {
                        out.push(Move {
                            from: from as u8,
                            to: to as u8,
                            piece: PAWN as u8,
                            promo: promo as u8,
                            ep: false,
                        });
                    }
                } else {
                    out.push(Move {
                        from: from as u8,
                        to: to as u8,
                        piece: PAWN as u8,
                        promo: 0,
                        ep,
                    });
                }
            }
        }
    }
    fn make(&self, m: Move) -> Position {
        let mut p = *self;
        let (me, them) = (self.side, self.side ^ 1);
        let (from, to) = (1u64 << m.from, 1u64 << m.to);
        // Capture: remove whatever enemy piece stands on `to` (en passant removes the pawn BEHIND `to`).
        let cap_sq = if m.ep {
            if me == 0 { m.to - 8 } else { m.to + 8 }
        } else {
            m.to
        };
        let cap = 1u64 << cap_sq;
        for k in 0..6 {
            p.piece[k] &= !cap;
        }
        p.color[them] &= !cap;
        let kind = if m.promo != 0 {
            m.promo as usize
        } else {
            m.piece as usize
        };
        p.piece[m.piece as usize] &= !from;
        p.piece[kind] |= to;
        p.color[me] = (p.color[me] & !from) | to;
        p.ep = (m.piece as usize == PAWN && (m.to as i32 - m.from as i32).abs() == 16)
            .then(|| (m.from + m.to) / 2);
        p.side = them;
        p
    }
}
fn perft(t: &Tables, p: &Position, depth: u32) -> u64 {
    let mut moves = Vec::with_capacity(48);
    p.pseudo_moves(t, &mut moves);
    let mut n = 0;
    for m in moves {
        let q = p.make(m);
        if q.in_check(t, p.side) {
            continue; // pseudo-legal move left our own king attacked: illegal (handles pins, check evasion, king walking into attack)
        }
        n += if depth <= 1 {
            1
        } else {
            perft(t, &q, depth - 1)
        };
    }
    n
}

fn section6_chess_perft() {
    let t = Tables::new();
    // Perft from the start position: published node counts (chessprogramming.org Perft Results). No castling/promotion/ep occurs before ply 5.
    let start = Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -");
    let expected = [20u64, 400, 8902, 197_281];
    let t1 = Instant::now();
    for (d, &e) in expected.iter().enumerate() {
        assert_eq!(
            perft(&t, &start, d as u32 + 1),
            e,
            "start position perft({})",
            d + 1
        );
    }
    let start_time = t1.elapsed();
    // "Position 3" of the CPW suite: no castling rights, but en passant, promotions and pins appear, so it exercises those code paths.
    let pos3 = Position::from_fen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - -");
    for (d, &e) in [14u64, 191, 2812, 43_238, 674_624].iter().enumerate() {
        assert_eq!(
            perft(&t, &pos3, d as u32 + 1),
            e,
            "position 3 perft({})",
            d + 1
        );
    }
    assert!(start.piece_on(4).is_some() && !start.in_check(&t, 0));
    println!(
        "6. chess: start perft 1-4 = {:?} in {:?}; position-3 perft 1-5 ok",
        expected, start_time
    );
}

fn main() {
    section6_chess_perft();
    println!("all chess move-generation sections verified");
}
