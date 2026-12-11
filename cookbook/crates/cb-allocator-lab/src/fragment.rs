//! Fragmentation: memory the allocator holds that the program cannot use.
//!
//! **Internal** fragmentation is rounding: a 33-byte request occupies a 48-byte block. **External** fragmentation is free
//! memory in the wrong place. In a size-class allocator it is free blocks of one class while another class needs a new
//! slab, so a program that changes its allocation sizes over time reserves more than its live data needs, and this
//! allocator never gives a slab back.

use crate::sizeclass::{SizeClass, Stats};
use perf_measure::rng::Rng;
use std::alloc::{GlobalAlloc, Layout};

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size, 8).unwrap()
}

/// Allocates `n` blocks of `size`, frees them all, then allocates `n` blocks of `size2`. Returns the stats after the first
/// phase's frees and after the second phase's allocations. If `size` and `size2` share a class the second phase reuses the
/// first's blocks and reserves nothing new.
pub fn two_phases(size: usize, size2: usize, n: usize) -> (Stats, Stats) {
    let a = SizeClass::new();
    let mut ptrs = Vec::with_capacity(n);
    // SAFETY: valid layouts; every block is freed once with the layout it was allocated with.
    unsafe {
        for _ in 0..n {
            ptrs.push(a.alloc(layout(size)));
        }
        for p in ptrs.drain(..) {
            a.dealloc(p, layout(size));
        }
        let after_free = a.stats();
        for _ in 0..n {
            ptrs.push(a.alloc(layout(size2)));
        }
        let after_second = a.stats();
        for p in ptrs.drain(..) {
            a.dealloc(p, layout(size2));
        }
        (after_free, after_second)
    }
}

/// A steady-state churn: keep `live` objects, and for `steps` steps free a random one and allocate a new one whose size is
/// `size(rng)`. Returns the stats at the end (with the live set still allocated, then freed).
pub fn churn(live: usize, steps: usize, size: impl Fn(&mut Rng) -> usize, seed: u64) -> Stats {
    let a = SizeClass::new();
    let mut r = Rng(seed);
    let mut objs: Vec<(*mut u8, usize)> = Vec::with_capacity(live);
    // SAFETY: valid layouts; each block is freed once with its own size.
    unsafe {
        for _ in 0..live {
            let s = size(&mut r);
            objs.push((a.alloc(layout(s)), s));
        }
        for _ in 0..steps {
            let i = r.below(live as u64) as usize;
            let (p, s) = objs[i];
            a.dealloc(p, layout(s));
            let ns = size(&mut r);
            objs[i] = (a.alloc(layout(ns)), ns);
        }
        let end = a.stats();
        for (p, s) in objs {
            a.dealloc(p, layout(s));
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_class_reuses_blocks_and_a_different_class_does_not() {
        let (_, same) = two_phases(40, 33, 10_000); // both class 48
        let (_, other) = two_phases(40, 70, 10_000); // class 48, then class 80
        assert!(other.reserved > same.reserved, "{} vs {}", other.reserved, same.reserved);
        assert_eq!(same.free, 0, "every freed block was reused");
        assert!(other.free > 0, "the old class's blocks sit idle");
    }

    #[test]
    fn rounding_is_the_whole_of_internal_fragmentation() {
        let (_, s) = two_phases(33, 33, 1000);
        assert_eq!(s.requested, 33 * 1000);
        assert_eq!(s.live, 48 * 1000);
        assert!((s.internal_fragmentation() - 15.0 / 48.0).abs() < 1e-9);
    }

    #[test]
    fn a_churn_with_a_fixed_size_reserves_barely_more_than_it_needs() {
        let s = churn(2000, 50_000, |_| 100, 1); // class 112
        assert!(s.unused_share() < 0.2, "{s:?}");
    }

    #[test]
    fn a_churn_with_varying_sizes_reserves_more_than_a_fixed_one() {
        let fixed = churn(2000, 100_000, |_| 100, 1);
        let varied = churn(2000, 100_000, |r| 16 + r.below(2000) as usize, 1);
        assert!(varied.reserved > fixed.reserved, "fixed {} varied {}", fixed.reserved, varied.reserved);
    }
}
