//! Writing assembly by hand with `core::arch::asm!`, and why you usually should not.
//!
//! The rule that decides it: use the compiler's intrinsic or a library function unless it produces the wrong instruction.
//! `u64::count_ones` already compiles to `popcnt` on x86-64 with `-C target-cpu=x86-64-v2` and to `cnt` on AArch64
//! (see the `k_popcount` rows). Writing it by hand here is an exercise in the syntax, and a way to check the compiler:
//! each hand-written version is tested against `count_ones` on random input.
//!
//! What `asm!` costs you: the compiler no longer understands the block. It cannot schedule across it, fold constants through
//! it, or inline-and-simplify it, and you must declare every register and flag it touches or the program is wrong in ways
//! no test of the block alone will find.

/// Population count with a single instruction. x86-64 needs the `popcnt` feature, which every CPU since 2008 has; this
/// function checks at run time and falls back, because executing `popcnt` on a CPU without it is an illegal instruction.
#[cfg(target_arch = "x86_64")]
pub fn popcount(x: u64) -> u32 {
    if std::is_x86_feature_detected!("popcnt") {
        let out: u64;
        // SAFETY: `popcnt` was detected; the block reads `x`, writes `out`, touches no memory and no stack, and
        // clobbers the flags (the default for `asm!` unless `preserves_flags` is given).
        unsafe { std::arch::asm!("popcnt {out}, {x}", x = in(reg) x, out = out(reg) out, options(pure, nomem, nostack)) };
        out as u32
    } else {
        x.count_ones()
    }
}

/// AArch64 has no scalar population count (before the FEAT_CSSC extension). The idiom moves the value to a vector
/// register, counts bits per byte with `cnt`, and adds the eight byte counts with `addv`.
#[cfg(target_arch = "aarch64")]
pub fn popcount(x: u64) -> u32 {
    let out: u64;
    // SAFETY: NEON is part of the AArch64 baseline. The block reads `x`, writes `out`, uses `v0` as scratch (declared as
    // a clobber), and touches no memory.
    unsafe {
        std::arch::asm!(
            "fmov d0, {x}",
            "cnt v0.8b, v0.8b",
            "addv b0, v0.8b",
            "fmov {out:w}, s0",
            x = in(reg) x,
            out = out(reg) out,
            out("v0") _,
            options(pure, nomem, nostack)
        )
    };
    out as u32
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub fn popcount(x: u64) -> u32 {
    x.count_ones()
}

/// Add with carry across two 64-bit halves, the primitive behind big-number addition. The compiler reaches the same
/// instructions through `u64::carrying_add` on nightly; on stable the carry chain is written out by hand in Rust and
/// the assembly below is the tool for when that is not enough.
#[cfg(target_arch = "x86_64")]
pub fn add128(a: (u64, u64), b: (u64, u64)) -> (u64, u64, bool) {
    let (mut lo, mut hi, carry): (u64, u64, u8);
    // SAFETY: only registers are used; `add` then `adc` consume and produce the carry flag inside the block, and
    // `setc` reads it before the block ends. The flags are clobbered, which `asm!` assumes by default.
    unsafe {
        std::arch::asm!(
            "add {lo}, {blo}",
            "adc {hi}, {bhi}",
            "setc {c}",
            lo = inout(reg) a.0 => lo,
            hi = inout(reg) a.1 => hi,
            blo = in(reg) b.0,
            bhi = in(reg) b.1,
            c = out(reg_byte) carry,
            options(pure, nomem, nostack)
        )
    };
    let _ = (&mut lo, &mut hi);
    (lo, hi, carry != 0)
}

#[cfg(target_arch = "aarch64")]
pub fn add128(a: (u64, u64), b: (u64, u64)) -> (u64, u64, bool) {
    let (lo, hi, carry): (u64, u64, u64);
    // SAFETY: only registers are used; `adds` sets the carry flag and `adcs` consumes it; `cset` reads it.
    unsafe {
        std::arch::asm!(
            "adds {lo}, {alo}, {blo}",
            "adcs {hi}, {ahi}, {bhi}",
            "cset {c}, cs",
            lo = out(reg) lo,
            hi = out(reg) hi,
            alo = in(reg) a.0,
            blo = in(reg) b.0,
            ahi = in(reg) a.1,
            bhi = in(reg) b.1,
            c = out(reg) carry,
            options(pure, nomem, nostack)
        )
    };
    (lo, hi, carry != 0)
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub fn add128(a: (u64, u64), b: (u64, u64)) -> (u64, u64, bool) {
    let x = (a.1 as u128) << 64 | a.0 as u128;
    let y = (b.1 as u128) << 64 | b.0 as u128;
    let (s, c) = x.overflowing_add(y);
    (s as u64, (s >> 64) as u64, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use perf_measure::rng::Rng;

    #[test]
    fn popcount_matches_count_ones_on_edges_and_random_values() {
        for x in [0u64, 1, 2, 3, u64::MAX, u64::MAX - 1, 1 << 63, 0x5555_5555_5555_5555, 0xAAAA_AAAA_AAAA_AAAA] {
            assert_eq!(popcount(x), x.count_ones(), "{x:#x}");
        }
        let mut r = Rng(77);
        for _ in 0..100_000 {
            let x = r.next_u64() >> r.below(64);
            assert_eq!(popcount(x), x.count_ones(), "{x:#x}");
        }
    }

    #[test]
    fn add128_matches_u128_arithmetic_including_every_carry_case() {
        let edges = [0u64, 1, u64::MAX, u64::MAX - 1, 1 << 63];
        let mut cases: Vec<((u64, u64), (u64, u64))> = Vec::new();
        for &a0 in &edges {
            for &a1 in &edges {
                for &b0 in &edges {
                    for &b1 in &edges {
                        cases.push(((a0, a1), (b0, b1)));
                    }
                }
            }
        }
        let mut r = Rng(78);
        for _ in 0..50_000 {
            cases.push(((r.next_u64(), r.next_u64()), (r.next_u64(), r.next_u64())));
        }
        for (a, b) in cases {
            let want = ((a.1 as u128) << 64 | a.0 as u128).overflowing_add((b.1 as u128) << 64 | b.0 as u128);
            let got = add128(a, b);
            assert_eq!((got.0, got.1, got.2), (want.0 as u64, (want.0 >> 64) as u64, want.1), "{a:?} + {b:?}");
        }
    }
}
