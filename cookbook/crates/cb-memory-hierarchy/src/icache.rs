//! The instruction cache: what a large hot code footprint costs.
//!
//! The core fetches instructions through a small L1 instruction cache (32 to 64 KiB) and decodes them into a cache of
//! micro-operations (the uop cache, a few thousand entries). A loop that calls the same few functions runs from there at
//! full speed. A loop that cycles through more code than fits must fetch from L2, and the front end, not the arithmetic,
//! sets the speed.
//!
//! The functions are `body::<K>`, one instantiation per constant `K`. Each body is straight-line code that mixes the input
//! with 60 constants derived from `K`. Because the constants differ, no two functions share machine code. The terms are
//! independent, so the work is cheap to execute and the time is dominated by fetch and decode once the footprint is large.
//! `fns.rs` holds the table of 1,024 instantiations. It was written by a script that draws the 1,024 constants from a
//! seeded random generator and prints `body::<K>,` four to a line.

/// Mixes `x` with 60 constants derived from `K`. Never inlined, so each instantiation is its own function.
#[inline(never)]
pub fn body<const K: u64>(x: u64) -> u64 {
    macro_rules! t {
        ($j:expr) => {
            (x ^ K.wrapping_add($j).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        };
    }
    t!(1).wrapping_add(t!(2))
        .wrapping_add(t!(3))
        .wrapping_add(t!(4))
        .wrapping_add(t!(5))
        .wrapping_add(t!(6))
        .wrapping_add(t!(7))
        .wrapping_add(t!(8))
        .wrapping_add(t!(9))
        .wrapping_add(t!(10))
        .wrapping_add(t!(11))
        .wrapping_add(t!(12))
        .wrapping_add(t!(13))
        .wrapping_add(t!(14))
        .wrapping_add(t!(15))
        .wrapping_add(t!(16))
        .wrapping_add(t!(17))
        .wrapping_add(t!(18))
        .wrapping_add(t!(19))
        .wrapping_add(t!(20))
        .wrapping_add(t!(21))
        .wrapping_add(t!(22))
        .wrapping_add(t!(23))
        .wrapping_add(t!(24))
        .wrapping_add(t!(25))
        .wrapping_add(t!(26))
        .wrapping_add(t!(27))
        .wrapping_add(t!(28))
        .wrapping_add(t!(29))
        .wrapping_add(t!(30))
        .wrapping_add(t!(31))
        .wrapping_add(t!(32))
        .wrapping_add(t!(33))
        .wrapping_add(t!(34))
        .wrapping_add(t!(35))
        .wrapping_add(t!(36))
        .wrapping_add(t!(37))
        .wrapping_add(t!(38))
        .wrapping_add(t!(39))
        .wrapping_add(t!(40))
        .wrapping_add(t!(41))
        .wrapping_add(t!(42))
        .wrapping_add(t!(43))
        .wrapping_add(t!(44))
        .wrapping_add(t!(45))
        .wrapping_add(t!(46))
        .wrapping_add(t!(47))
        .wrapping_add(t!(48))
        .wrapping_add(t!(49))
        .wrapping_add(t!(50))
        .wrapping_add(t!(51))
        .wrapping_add(t!(52))
        .wrapping_add(t!(53))
        .wrapping_add(t!(54))
        .wrapping_add(t!(55))
        .wrapping_add(t!(56))
        .wrapping_add(t!(57))
        .wrapping_add(t!(58))
        .wrapping_add(t!(59))
        .wrapping_add(t!(60))
}

include!("fns.rs");

/// Calls the first `distinct` functions of the table in order, `calls` times in all, feeding each result to the next call.
/// The order is perfectly predictable, so the branch predictor is not the variable. The code footprint is.
#[inline(never)]
pub fn call_cycle(distinct: usize, calls: usize, mut x: u64) -> u64 {
    let d = distinct.clamp(1, TABLE.len());
    let mut i = 0usize;
    for _ in 0..calls {
        x = TABLE[i](x);
        i += 1;
        if i == d {
            i = 0;
        }
    }
    x
}

/// Median size in bytes of the `body` functions in an executable, from `nm -S` (Unix; `None` when `nm` is missing).
pub fn body_size(exe: &std::path::Path) -> Option<u64> {
    let out = std::process::Command::new("nm").args(["-S", "-C"]).arg(exe).output().ok()?;
    let mut sizes: Vec<u64> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("icache::body::<"))
        .filter_map(|l| u64::from_str_radix(l.split_whitespace().nth(1)?, 16).ok())
        .collect();
    if sizes.is_empty() {
        return None;
    }
    sizes.sort_unstable();
    Some(sizes[sizes.len() / 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_table_holds_1024_functions_with_distinct_behaviour() {
        assert_eq!(TABLE.len(), 1024);
        let outs: HashSet<u64> = TABLE.iter().map(|f| f(12345)).collect();
        assert_eq!(outs.len(), 1024);
    }

    #[test]
    fn the_cycle_is_deterministic_and_depends_on_the_footprint() {
        assert_eq!(call_cycle(4, 100, 1), call_cycle(4, 100, 1));
        assert_ne!(call_cycle(4, 100, 1), call_cycle(5, 100, 1));
        assert_eq!(call_cycle(0, 3, 1), call_cycle(1, 3, 1)); // clamped to one function
    }
}
