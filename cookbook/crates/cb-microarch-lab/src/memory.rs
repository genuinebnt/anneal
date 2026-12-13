//! Memory effects that a profiler shows as "slow loads" with nothing wrong in the source: store forwarding and loads that
//! cross a cache line.
//!
//! **Store forwarding.** A load that reads bytes a recent store wrote is answered from the store buffer, in about four to
//! five cycles, without waiting for the cache. That works only when one store covers the whole load. If two narrow stores
//! feed one wide load, the hardware cannot merge them, so the load waits until both reach the cache. The penalty is roughly
//! a dozen cycles on x86-64 cores.
//!
//! **Line splits.** The cache moves 64-byte lines. A load that starts inside a line and ends in the next needs two accesses.

use std::ptr::{read_unaligned, read_volatile, write_volatile};

/// Two 64-byte lines, aligned to 64 so that offsets are offsets into a line.
#[repr(C, align(64))]
pub struct Lines(pub [u8; 128]);

impl Default for Lines {
    fn default() -> Self {
        Lines([0; 128])
    }
}

/// `n` rounds of: store a `u64`, load the same `u64`, add one. The load is forwarded from the store, so the chain costs
/// the forwarding latency plus one add.
#[inline(never)]
pub fn forward_same(slot: &mut u64, n: usize) -> u64 {
    let p = slot as *mut u64;
    let mut x = 1u64;
    for _ in 0..n {
        // SAFETY: `p` comes from a unique reference and is valid and aligned for 8 bytes.
        unsafe {
            write_volatile(p, x);
            x = read_volatile(p).wrapping_add(1);
        }
    }
    x
}

/// The same chain, but the store is two 4-byte halves and the load is 8 bytes. No single store holds all the bytes of the
/// load, so forwarding fails and the load waits for the stores to commit.
#[inline(never)]
pub fn forward_split(slot: &mut u64, n: usize) -> u64 {
    let p = slot as *mut u64 as *mut u32;
    let mut x = 1u64;
    for _ in 0..n {
        // SAFETY: `p` and `p + 1` are the two valid, aligned halves of the slot.
        unsafe {
            write_volatile(p, x as u32);
            write_volatile(p.add(1), (x >> 32) as u32);
            x = read_volatile(p as *const u64).wrapping_add(1);
        }
    }
    x
}

/// A chain of `n` unaligned 8-byte loads at byte offset `off` of the buffer. Each load's address depends on the previous
/// load's value (always zero, but the core does not know), so the time is the load-to-use latency of that access.
#[inline(never)]
pub fn load_chain(lines: &Lines, off: usize, n: usize) -> u64 {
    assert!(off + 8 < lines.0.len());
    let base = lines.0.as_ptr();
    let mut x = 0u64;
    for _ in 0..n {
        // SAFETY: `off + 1 + 8 <= 128`, so every read is inside the buffer. `x` is always 0 or 1 here because the buffer is
        // zeroed, but the compiler cannot know that, which keeps the chain.
        x = unsafe { read_unaligned(base.add(off + (x as usize & 1)) as *const u64) };
    }
    x
}

/// True when an 8-byte access at `off` crosses a 64-byte line.
pub fn crosses_line(off: usize) -> bool {
    off % 64 + 8 > 64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarding_chains_count_the_same_steps() {
        let mut a = 0u64;
        let mut b = 0u64;
        assert_eq!(forward_same(&mut a, 1000), 1001);
        assert_eq!(forward_split(&mut b, 1000), 1001);
    }

    #[test]
    fn load_chain_reads_zeros() {
        let l = Lines::default();
        for off in [0, 8, 56, 60, 63, 64, 112] {
            assert_eq!(load_chain(&l, off, 10), 0);
        }
    }

    #[test]
    fn line_crossing_rule() {
        assert!(!crosses_line(0) && !crosses_line(56) && !crosses_line(64));
        assert!(crosses_line(57) && crosses_line(60) && crosses_line(63) && crosses_line(121));
    }
}
