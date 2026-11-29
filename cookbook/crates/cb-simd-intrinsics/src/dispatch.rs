//! The dispatch table: one struct of plain `fn` pointers per variant, the list of variants this CPU supports, and the
//! one the program picks. A `#[target_feature]` kernel is wrapped in a closure here, after the CPU check, so the rest of
//! the crate only ever calls safe `fn` pointers.

use std::sync::OnceLock;

#[cfg(target_arch = "aarch64")]
use crate::neon;
use crate::portable;
use crate::scalar;
#[cfg(target_arch = "x86_64")]
use crate::{avx2, sse2};
type SumU8 = fn(&[u8]) -> u64;
type SumU32 = fn(&[u32]) -> u64;
type SumF32 = fn(&[f32]) -> f32;
type DotF32 = fn(&[f32], &[f32]) -> f32;
type MaxU8 = fn(&[u8]) -> u8;
type FindByte = fn(&[u8], u8) -> Option<usize>;
type CountByte = fn(&[u8], u8) -> usize;
type AsciiPrefix = fn(&[u8]) -> usize;
type Popcount = fn(&[u8]) -> u64;
type SatAdd = fn(&[u8], &[u8], &mut [u8]);

#[derive(Clone, Copy)]
pub struct Kernels {
    pub name: &'static str,
    pub sum_u8: SumU8,
    pub sum_u32: SumU32,
    pub sum_f32: SumF32,
    pub dot_f32: DotF32,
    pub max_u8: MaxU8,
    pub find_byte: FindByte,
    pub count_byte: CountByte,
    pub ascii_prefix: AsciiPrefix,
    pub popcount: Popcount,
    pub sat_add: SatAdd,
}

/// Build a table from a module whose functions are safe to call on this CPU.
macro_rules! table {
    ($name:literal, $m:ident) => {
        Kernels {
            name: $name,
            sum_u8: $m::sum_u8,
            sum_u32: $m::sum_u32,
            sum_f32: $m::sum_f32,
            dot_f32: $m::dot_f32,
            max_u8: $m::max_u8,
            find_byte: $m::find_byte,
            count_byte: $m::count_byte,
            ascii_prefix: $m::ascii_prefix,
            popcount: $m::popcount,
            sat_add: $m::sat_add,
        }
    };
}

pub fn variants() -> Vec<Kernels> {
    let mut v = vec![table!("scalar", scalar), table!("portable", portable)];
    #[cfg(target_arch = "aarch64")]
    v.push(neon_table()); // NEON (ASIMD) is mandatory on AArch64: no detection needed
    #[cfg(target_arch = "x86_64")]
    {
        v.push(sse2_table()); // SSE2 is part of the x86_64 baseline
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            v.push(avx2_table());
        }
    }
    v
}

/// Chosen once, then a plain load: the "function-pointer table behind a OnceLock" pattern (cf. how `memchr` and glibc ifuncs work).
pub fn best() -> &'static Kernels {
    static BEST: OnceLock<Kernels> = OnceLock::new();
    BEST.get_or_init(|| *variants().last().unwrap())
}

/// Wrap a `#[target_feature]` fn in a closure that coerces to a plain `fn` pointer (such fns are `unsafe` to call from
/// code that does not itself enable the feature, even when the build already does, so the check is made once, by the caller).
macro_rules! tf {
    ($f:path; $($a:ident),+) => {
        // SAFETY: only reachable through a `*_table()` fn that `variants()` calls when the CPU has the feature: NEON is
        // mandatory on AArch64, SSE2 on x86_64, and AVX2+FMA are checked with `is_x86_feature_detected!` first.
        |$($a),+| unsafe { $f($($a),+) }
    };
}
#[cfg(target_arch = "aarch64")]
fn neon_table() -> Kernels {
    Kernels {
        name: "neon",
        sum_u8: tf!(neon::sum_u8; a),
        sum_u32: tf!(neon::sum_u32; a),
        sum_f32: tf!(neon::sum_f32; a),
        dot_f32: tf!(neon::dot_f32; a, b),
        max_u8: tf!(neon::max_u8; a),
        find_byte: tf!(neon::find_byte; a, n),
        count_byte: tf!(neon::count_byte; a, n),
        ascii_prefix: tf!(neon::ascii_prefix; a),
        popcount: tf!(neon::popcount; a),
        sat_add: tf!(neon::sat_add; a, b, o),
    }
}
#[cfg(target_arch = "x86_64")]
fn sse2_table() -> Kernels {
    Kernels {
        name: "sse2",
        sum_u8: tf!(sse2::sum_u8; a),
        sum_u32: portable::sum_u32,
        sum_f32: portable::sum_f32,
        dot_f32: portable::dot_f32,
        max_u8: tf!(sse2::max_u8; a),
        find_byte: tf!(sse2::find_byte; a, n),
        count_byte: tf!(sse2::count_byte; a, n),
        ascii_prefix: tf!(sse2::ascii_prefix; a),
        popcount: portable::popcount,
        sat_add: tf!(sse2::sat_add; a, b, o),
    }
}
#[cfg(target_arch = "x86_64")]
fn avx2_table() -> Kernels {
    Kernels {
        name: "avx2",
        sum_u8: tf!(avx2::sum_u8; a),
        sum_u32: tf!(avx2::sum_u32; a),
        sum_f32: tf!(avx2::sum_f32; a),
        dot_f32: tf!(avx2::dot_f32; a, b),
        max_u8: tf!(avx2::max_u8; a),
        find_byte: tf!(avx2::find_byte; a, n),
        count_byte: tf!(avx2::count_byte; a, n),
        ascii_prefix: tf!(avx2::ascii_prefix; a),
        popcount: tf!(avx2::popcount; a),
        sat_add: tf!(avx2::sat_add; a, b, o),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_is_chosen_once_and_is_the_last_supported_variant() {
        let first = best() as *const Kernels;
        assert_eq!(
            first,
            best() as *const Kernels,
            "the OnceLock hands out the same table"
        );
        assert_eq!(best().name, variants().last().unwrap().name);
    }
}
