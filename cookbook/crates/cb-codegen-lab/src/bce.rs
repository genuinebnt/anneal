//! Bounds-check elimination.
//!
//! Safe indexing costs a comparison and a branch to a panic. One check is nearly free: the branch is well predicted and
//! the comparison runs beside other work. The real cost appears when a check **blocks an optimization**, most often
//! vectorization, because a loop that can panic in the middle cannot be reordered freely.
//!
//! The seven functions in `snippets/bce.rs` read a slice in different ways. The tests establish, per function, whether a
//! check survives and whether the loop vectorizes. `cargo run --release -p cb-codegen-lab` times them.

include!("../snippets/bce.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts_for;
    use perf_measure::rng::Rng;

    fn data(len: usize, seed: u64) -> Vec<u32> {
        let mut r = Rng(seed);
        (0..len).map(|_| r.next_u64() as u32).collect()
    }

    fn reference(v: &[u32], n: usize) -> u32 {
        v[..n].iter().fold(0u32, |a, &b| a.wrapping_add(b))
    }

    /// Every way to sum a prefix agrees with the plain fold, for lengths around the 4-wide and 8-wide boundaries.
    #[test]
    fn prefix_sums_agree_with_the_reference() {
        for len in (0..70).chain([127, 128, 129, 1000, 4097]) {
            let v = data(len, len as u64);
            for n in [0, len / 2, len] {
                let want = reference(&v, n);
                assert_eq!(bce_indexed(&v, n), want, "indexed len {len} n {n}");
                assert_eq!(bce_prefix(&v, n), want, "prefix len {len} n {n}");
                assert_eq!(bce_iter(&v, n), want, "iter len {len} n {n}");
                assert_eq!(bce_chunks(&v, n), want, "chunks len {len} n {n}");
            }
        }
    }

    #[test]
    fn asking_for_more_than_the_slice_holds_panics_in_every_checked_version() {
        let v = data(10, 1);
        for f in [bce_indexed, bce_prefix, bce_iter, bce_chunks] {
            assert!(std::panic::catch_unwind(|| f(&v, 11)).is_err());
        }
    }

    #[test]
    fn gathers_agree_when_the_indexes_are_valid() {
        let v = data(1000, 2);
        let mut r = Rng(3);
        let idx: Vec<u32> = (0..5000).map(|_| r.below(1000) as u32).collect();
        let want = idx.iter().fold(0u32, |a, &i| a.wrapping_add(v[i as usize]));
        assert_eq!(bce_gather_checked(&v, &idx), want);
        assert_eq!(unsafe { bce_gather_unchecked(&v, &idx) }, want);
        assert_eq!(bce_gather_clamped(&v, &idx), want);
        // The checked and clamped versions differ on a bad index: one panics, the other reads the last element.
        let bad = [5u32, 5000];
        assert!(std::panic::catch_unwind(|| bce_gather_checked(&v, &bad)).is_err());
        assert_eq!(bce_gather_clamped(&v, &bad), v[5].wrapping_add(v[999]));
    }

    /// The assembly facts. They describe the compiler this crate is built with.
    #[test]
    fn the_assembly_says_which_checks_survive_and_which_loops_vectorize() {
        let names = ["bce_indexed", "bce_prefix", "bce_iter", "bce_chunks", "bce_gather_checked", "bce_gather_unchecked", "bce_gather_clamped"];
        let f: std::collections::HashMap<_, _> = facts_for(include_str!("../snippets/bce.rs"), &names).into_iter().collect();
        let per_element = |n: &str| f[n].calls.iter().any(|c| c.contains("panic_bounds_check"));
        // A check is still there when the bound is unrelated to the slice, but the loop vectorizes: the check is hoisted.
        assert!(per_element("bce_indexed") && f["bce_indexed"].simd);
        // Slicing first, or iterating, leaves only the one slice check (a `slice_index_fail` call), and the loop vectorizes.
        for n in ["bce_prefix", "bce_iter", "bce_chunks"] {
            assert!(!per_element(n) && f[n].simd, "{n}: {:?}", f[n]);
            assert!(f[n].calls.iter().any(|c| c.contains("slice_index_fail")), "{n}");
        }
        // A data-dependent index keeps a check per element, and the loop cannot use plain vector loads.
        assert!(per_element("bce_gather_checked") && !f["bce_gather_checked"].simd);
        // `get_unchecked` removes the check and the call to panic; it does not make the gather vectorize.
        assert!(f["bce_gather_unchecked"].calls.is_empty() && !f["bce_gather_unchecked"].simd);
        // Clamping with `min` does not convince the compiler the index is in range: a check remains.
        assert!(per_element("bce_gather_clamped"));
    }
}
