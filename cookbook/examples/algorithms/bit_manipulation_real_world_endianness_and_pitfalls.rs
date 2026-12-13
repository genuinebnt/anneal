//! RECIPE 5357 (bits): byte order (to/from_be_bytes, swap_bytes) and the Rust pitfalls with shifts, signed numbers, casts and the checked_/wrapping_/overflowing_/saturating_ families.
//! LEVEL: intermediate
//! Use in: protocol parsers, file formats, any code that shifts, casts or overflows on purpose.   Run: cargo run --release --example bit_manipulation_real_world_endianness_and_pitfalls
//! COMMON USES: network byte order in protocol parsers, file formats with a fixed byte order, overflow-safe arithmetic in counters and parsers.
#![allow(dead_code)]
//!
//! WHAT: section 14 converts between bytes and integers in both byte orders and checks the round trips on this host. Section 15 collects the
//! traps: a shift count at or past the bit width, signed shifts (arithmetic, so the sign spreads), rotations, the four overflow families
//! (checked, wrapping, overflowing, saturating) and what `as` does when a value does not fit.
//! RUST NOTES: shifting by >= the bit width PANICS in debug builds and is masked (wraps the count) in release: never write `1u32 << n` with n possibly 32;
//! use `checked_shl`, or branch (section 2 shows the prefix-mask case). `<<` on signed integers never checks lost bits, only the shift COUNT.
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
//! See also: examples/interview/key_bit_tricks_with_rust_pitfalls.rs (two of these pitfalls as interview questions).
//! Read: https://doc.rust-lang.org/std/primitive.u32.html  https://graphics.stanford.edu/~seander/bithacks.html
//!
//! TRY NEXT:
//!   - [S] Run this file in a debug build (`cargo run --example bit_manipulation_real_world_endianness_and_pitfalls`) and compare the last line with the release run. Why does it differ?
//!   - [S] Write `u32::from_be_bytes` by hand with shifts and ORs and check it on random words against the std version.
//!   - [M] Parse a length-prefixed big-endian record format (u16 length, then the bytes) with `checked_` arithmetic only, and fuzz it with random truncated buffers.

use std::hint::black_box;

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
}

// =====================================================================================================================
// 14. Endianness and byte order.
// =====================================================================================================================
fn section14_endianness() {
    let x: u32 = 0x1234_5678;
    assert_eq!(x.to_be_bytes(), [0x12, 0x34, 0x56, 0x78]);
    assert_eq!(x.to_le_bytes(), [0x78, 0x56, 0x34, 0x12]);
    assert_eq!(u32::from_be_bytes([0x12, 0x34, 0x56, 0x78]), x);
    assert_eq!(x.swap_bytes(), 0x7856_3412);
    // Network byte order is big-endian: to_be() is a no-op on big-endian hosts and a swap on little-endian ones.
    assert_eq!(
        x.to_be(),
        if cfg!(target_endian = "little") {
            x.swap_bytes()
        } else {
            x
        }
    );
    assert_eq!(
        x.to_ne_bytes(),
        if cfg!(target_endian = "little") {
            x.to_le_bytes()
        } else {
            x.to_be_bytes()
        }
    );
    let mut r = Rng(0xE4D1);
    for _ in 0..10_000 {
        let v = r.next();
        assert_eq!(u64::from_be_bytes(v.to_be_bytes()), v);
        assert_eq!(u64::from_le_bytes(v.to_be_bytes()), v.swap_bytes());
        assert_eq!(v.swap_bytes().swap_bytes(), v);
        // Manual shift-and-or assembly equals from_be_bytes: what you write when you parse a header byte by byte (and what LLVM turns into one load + bswap).
        let b = v.to_be_bytes();
        let manual = b.iter().fold(0u64, |a, &byte| a << 8 | byte as u64);
        assert_eq!(manual, v);
    }
    // Reading an unaligned integer out of a byte slice without unsafe: slice -> array via try_into.
    let buf = [0u8, 1, 2, 3, 4, 5, 6, 7, 8];
    let v = u32::from_le_bytes(buf[3..7].try_into().unwrap());
    assert_eq!(v, 0x0605_0403);
    println!(
        "14. endianness: to/from_{{be,le}}_bytes, swap_bytes, to_be verified on this {}-endian host",
        if cfg!(target_endian = "little") {
            "little"
        } else {
            "big"
        }
    );
}

// =====================================================================================================================
// 15. Rust pitfalls with shifts, signed numbers and the checked_/wrapping_/overflowing_/saturating_ families.
// =====================================================================================================================
#[allow(clippy::eq_op, clippy::precedence)] // the asserts spell out what each operator does, on purpose
fn section15_pitfalls() {
    let n = black_box(32u32);
    // `1u32 << n` with n = 32 panics in debug ("attempt to shift left with overflow") but silently becomes `1 << 0` in release. Both are bugs: be explicit.
    assert_eq!(1u32.checked_shl(n), None);
    assert_eq!(
        1u32.wrapping_shl(n),
        1,
        "wrapping_shl reduces the COUNT modulo the width, it does not shift the bits out"
    );
    assert_eq!(1u32.overflowing_shl(n), (1, true));
    assert_eq!(1u32.checked_shl(31), Some(1 << 31));
    // Bits shifted out are silently lost; only the count is checked.
    assert_eq!(0xFFu8 << black_box(4), 0xF0);
    assert_eq!(
        1i32 << black_box(31),
        i32::MIN,
        "<< on signed ints can flip the sign bit with no panic"
    );
    // Shifts: `>>` is arithmetic for signed, logical for unsigned.
    assert_eq!(-8i32 >> 1, -4);
    assert_eq!((-8i32 as u32) >> 1, 0x7FFF_FFFC);
    assert_eq!(-1i32 >> 31, -1);
    // Rotate keeps every bit; shift drops them.
    assert_eq!(0x8000_0001u32.rotate_left(1), 0x0000_0003);
    assert_eq!(0x8000_0001u32 << 1, 0x0000_0002);
    assert_eq!(0x1u32.rotate_right(1), 0x8000_0000);
    assert_eq!(
        0x1234_5678u32.rotate_left(32),
        0x1234_5678,
        "rotate counts are taken modulo the width: no panic"
    );
    // Arithmetic families on the edge.
    assert_eq!(i32::MAX.checked_add(1), None);
    assert_eq!(i32::MAX.wrapping_add(1), i32::MIN);
    assert_eq!(i32::MAX.overflowing_add(1), (i32::MIN, true));
    assert_eq!(i32::MAX.saturating_add(1), i32::MAX);
    assert_eq!(i32::MIN.checked_abs(), None);
    assert_eq!(i32::MIN.unsigned_abs(), 1 << 31);
    assert_eq!(i32::MIN.checked_neg(), None);
    assert_eq!(0u32.checked_sub(1), None);
    assert_eq!(0u32.wrapping_sub(1), u32::MAX);
    assert_eq!(5u8.saturating_sub(9), 0);
    // `as` casts truncate or reinterpret silently; `try_from` reports.
    assert_eq!(300i32 as u8, 44);
    assert_eq!(-1i32 as u32, u32::MAX);
    assert_eq!(
        -1i8 as u8 as u32, 255,
        "sign-extends first when going signed -> wider: -1i8 as u32 would be u32::MAX"
    );
    assert_eq!(-1i8 as u32, u32::MAX);
    assert!(u8::try_from(300i32).is_err());
    // Comparators: `a - b` as an Ordering overflows for i32 extremes; use cmp.
    let (a, b) = (black_box(i32::MIN), black_box(1i32));
    assert!(
        a.wrapping_sub(b) > 0,
        "i32::MIN - 1 wraps to MAX, so a - b > 0 would say MIN > 1"
    );
    assert!(a.cmp(&b).is_lt());
    // Precedence: `==` binds tighter than `&` in C but NOT in Rust? In Rust, `&` binds tighter than `==`; still parenthesise for readers.
    let (flags, bit) = (0b101u8, 0b100u8);
    assert!(flags & bit == bit);
    assert_eq!(1 + 2 << 3, 24, "+ binds tighter than <<: (1 + 2) << 3");
    // Debug-vs-release is a real difference: `cfg!(debug_assertions)` tells which one this run is.
    println!(
        "15. pitfalls: shift-count, signed shifts, rotate, checked/wrapping families, casts verified (debug_assertions = {})",
        cfg!(debug_assertions)
    );
}

fn main() {
    section14_endianness();
    section15_pitfalls();
    println!("all endianness and pitfall sections verified");
}
