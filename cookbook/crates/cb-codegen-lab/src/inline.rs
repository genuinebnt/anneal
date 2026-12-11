//! Inlining, and the error path that should stay out of the way.
//!
//! A call costs a few cycles, but the larger price is what it prevents: while a function is a black box the compiler
//! cannot keep values in registers across it, unroll the loop around it, or vectorize it. `#[inline]` hints are requests,
//! with one exception: `#[inline(never)]` is a promise the compiler keeps.
//!
//! `#[cold]` is a different tool. It says "this path almost never runs". The compiler moves the call out of the
//! straight-line code and the hot function gets smaller, which helps the instruction cache and the decoder.

include!("../snippets/inline.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts_for;
    use perf_measure::rng::Rng;

    fn data() -> Vec<u32> {
        let mut r = Rng(5);
        (0..10_000).map(|_| r.next_u64() as u32).collect()
    }

    #[test]
    fn the_three_loops_compute_the_same_hash_up_to_their_seeds() {
        // The seeds differ (7, 8, 9) so LLVM keeps three symbols; the helper is the same, so with equal seeds all agree.
        let v = data();
        let by_hand = |seed: u32| v.iter().fold(seed, |h, &x| h.wrapping_mul(31).wrapping_add(x));
        assert_eq!(inl_hash_never(&v), by_hand(7));
        assert_eq!(inl_hash_always(&v), by_hand(8));
        assert_eq!(inl_hash_default(&v), by_hand(9));
        assert_eq!(inl_hash_never(&[]), 7);
    }

    #[test]
    fn digits_parse_and_the_error_paths_panic_with_the_byte() {
        for b in b'0'..=b'9' {
            assert_eq!(inl_digit_inline(b), (b - b'0') as u32);
            assert_eq!(inl_digit_cold(b), (b - b'0') as u32);
        }
        for f in [inl_digit_inline, inl_digit_cold] {
            let err = std::panic::catch_unwind(|| f(b'x')).unwrap_err();
            let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
            assert!(msg.contains("0x78"), "{msg}");
        }
    }

    #[test]
    fn never_keeps_a_call_in_the_loop_and_the_other_hints_remove_it() {
        let f: std::collections::HashMap<_, _> = facts_for(include_str!("../snippets/inline.rs"), &["inl_hash_never", "inl_hash_always", "inl_hash_default"]).into_iter().collect();
        assert!(f["inl_hash_never"].calls.iter().any(|c| c.contains("inl_add_never")));
        assert!(f["inl_hash_always"].calls.is_empty());
        // The compiler inlines the tiny helper by itself: `default` and `always` give the same machine code size.
        assert!(f["inl_hash_default"].calls.is_empty());
        assert_eq!(f["inl_hash_always"].instructions, f["inl_hash_default"].instructions);
    }

    #[test]
    fn a_cold_error_path_keeps_the_hot_function_small() {
        let f: std::collections::HashMap<_, _> = facts_for(include_str!("../snippets/inline.rs"), &["inl_digit_inline", "inl_digit_cold"]).into_iter().collect();
        assert!(f["inl_digit_cold"].instructions * 2 < f["inl_digit_inline"].instructions, "{} vs {}", f["inl_digit_cold"].instructions, f["inl_digit_inline"].instructions);
        assert!(f["inl_digit_inline"].calls.iter().any(|c| c.contains("format")), "the inline version formats in the hot function");
        assert!(f["inl_digit_cold"].calls.iter().any(|c| c.contains("inl_fail")));
    }
}
