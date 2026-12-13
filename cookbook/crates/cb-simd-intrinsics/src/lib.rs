//! RECIPE 444 (perf): explicit SIMD with `std::arch`: NEON and SSE2/AVX2 kernels, runtime dispatch, and tail handling.
//! LEVEL: advanced
//! Use in: byte scanning (memchr-like), checksums, validation fast paths, image/pixel math, bitmaps.   Run: cargo run --release -p cb-simd-intrinsics
//!
//! WHAT: ten kernels (sum of u8/u32/f32, f32 dot product, u8 max, find-first-byte, count-byte, ASCII prefix length ->
//! UTF-8 validation, popcount of a bitmap, saturating add of two u8 "images") each written FOUR ways: `scalar` (the
//! obviously-correct reference), `portable` (plain Rust shaped so LLVM auto-vectorises it), `neon` (AArch64, always
//! present there) and `sse2` / `avx2` (x86_64; AVX2 chosen at run time). Every variant is tested against `scalar`.
//!
//! WHY: auto-vectorisation fails on early exits (find), on horizontal tricks (movemask, SAD, popcount tables) and on float
//! reductions (not associative). Intrinsics give you the exact instruction. The price is one copy of the code per ISA.
//!
//! HOW (the pattern every kernel follows):
//!  1. `as_chunks::<N>()` splits the slice into `&[[T; N]]` blocks plus a `< N` remainder. The remainder is handled by a
//!     scalar loop (simple and obviously right; the production trick is one overlapping final load instead).
//!  2. Loads are UNALIGNED (`vld1q_u8`, `_mm_loadu_si128`, `_mm256_loadu_si256`). On every CPU of the last decade an
//!     unaligned load of data that does not straddle a cache line costs the same as an aligned one, so there is no
//!     "peel the unaligned head" loop: the head is just block 0. The test below slides the start 0..64 bytes.
//!  3. Accumulate in narrow lanes and widen BEFORE they overflow (u8 counters flush every 255 blocks, u16 every 64..1024).
//!  4. Horizontal reduction once at the end (`vaddvq_*`, `vmaxvq_*`, SAD against zero, shuffle+add).
//!  5. movemask: x86 has `pmovmskb` (1 bit per byte). NEON has none; the idiom is `vshrn_n_u16::<4>` (shift right and narrow)
//!     which packs the 16 compare bytes into a 64-bit value with 4 bits per byte, so the first match is `trailing_zeros() / 4`.
//!  6. Dispatch: `variants()` lists what this CPU supports (`is_x86_feature_detected!` is a cached atomic read); `best()`
//!     picks once into a `OnceLock<Kernels>`, a struct of plain `fn` pointers. The indirect call costs ~1 ns, so give each
//!     call enough work (hundreds of bytes). A `#[target_feature(enable = "avx2")]` fn is only sound to call after
//!     detection, so the x86 table entries are wrapped in one `unsafe` closure per kernel after the check.
//!
//! `std::simd` (portable SIMD): OBSERVED on this machine (rustc 1.98.1 stable): `use std::simd::f32x4;` fails with
//! `E0658 use of unstable library feature portable_simd` (tracking issue 86656). So on stable you either use
//! `std::arch` per ISA (this file), write auto-vectorisable code (the `portable` variant), or use crates: `wide`
//! (stable portable vector types), `pulp` (safe runtime-dispatched SIMD closures) and `memchr` (production byte search
//! with exactly these NEON/SSE2/AVX2 kernels plus Teddy multi-pattern search).
//!
//! HONEST RESULT (Apple M4 Pro): LLVM already auto-vectorises the plain `scalar` sum_u8, max_u8, popcount and sat_add (they are
//! memory-bound, ~1.0-1.6x for NEON), so intrinsics buy nothing there; they win big (7-30x) where the loop has an early exit
//! (find_byte, ascii_prefix), a compare+count pattern (count_byte) or a float reduction (sum_f32, dot_f32). Measure first.
//!
//! FOOTGUNS: (1) calling an `avx2` function on a CPU without it is undefined behaviour, never skip the detection.
//! (2) `-C target-cpu=native` makes the `portable` variant use AVX2/AVX-512 too but the binary then only runs on that CPU.
//! (3) Float sums change with association order: compare with a tolerance (or with integer-valued floats as here).
//! (4) 256-bit AVX on some older Intel/AMD cores lowers clocks; benchmark on the target hardware.
//!
//! COMMON USES: the `memchr` crate (used by ripgrep, `regex`, `bstr`), simdjson-style parsers and Lemire's SIMD UTF-8
//! validation (arXiv 2010.03090), base64/hex codecs, image blending and alpha compositing, bitmap indexes
//! (popcount over bitsets, Roaring-style), database column scans (sum/min/max/count with predicate), checksum loops.
//! Read: "Algorithms for Modern Hardware" SIMD chapter https://en.algorithmica.org/hpc/simd/ ; https://doc.rust-lang.org/core/arch/index.html ;
//! https://github.com/BurntSushi/memchr ; https://docs.rs/wide ; https://docs.rs/pulp ; https://arxiv.org/abs/2010.03090 ;
//! https://branchfree.org/2019/04/01/fitting-my-head-through-the-arm-holes-or-two-sequences-to-substitute-for-the-missing-pmovmskb-instruction-on-arm-neon/ ;
//! https://github.com/rust-lang/rust/issues/86656

// Read the modules in this order: scalar (the reference), portable (auto-vectorised), then the one intrinsics module
// your CPU compiles (neon on AArch64; sse2 and avx2 on x86_64), dispatch (the table of fn pointers and the runtime
// choice), and utf8 (validation built on ascii_prefix). checks and bench are what the binary runs.
#[cfg(target_arch = "x86_64")]
mod avx2; // x86_64 AVX2 + FMA kernels, used only after is_x86_feature_detected!
pub mod bench; // GB/s of every kernel in every variant
pub mod checks; // every variant against scalar, and UTF-8 against std
mod dispatch; // the Kernels table, variants() and best()
#[cfg(target_arch = "aarch64")]
mod neon; // AArch64 NEON kernels and the movemask emulation
mod portable; // plain Rust that LLVM auto-vectorises
mod scalar; // the obviously-correct reference
#[cfg(target_arch = "x86_64")]
mod sse2; // x86_64 SSE2 baseline kernels
mod utf8; // UTF-8 validation on top of ascii_prefix

pub use dispatch::{Kernels, best, variants};
#[cfg(target_arch = "aarch64")]
pub use neon::nibble_mask;
pub use utf8::validate_utf8;

/// Tiny seeded xorshift64 generator for the checks and the benchmark inputs.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
