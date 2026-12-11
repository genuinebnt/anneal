//! A pointer chase: the latency ladder.
//!
//! A chain of loads, each of whose address is the value of the one before, cannot be overlapped or prefetched, so its time
//! per step is the latency of whichever level of memory holds the data. Link the nodes in one random cycle through a buffer
//! of a chosen size and walk it. Small buffers fit in L1 and run at a few cycles per step. As the buffer outgrows each
//! cache, the time per step steps up to the latency of the next level. The sizes at which it steps are the cache sizes.
//!
//! Each node fills a whole 64-byte line, so a buffer of `n` nodes occupies exactly `64 * n` bytes of lines, and a visit
//! to one node never warms its neighbour.

use perf_measure::rng::Rng;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub struct Node {
    pub next: u32,
    _pad: [u8; 60],
}

/// A random permutation of `0..n` that is a single cycle (Sattolo's algorithm): `next[i]` is the node after `i`, and
/// following `next` from any node visits every node once before it returns.
pub fn single_cycle(n: usize, seed: u64) -> Vec<u32> {
    let mut p: Vec<u32> = (0..n as u32).collect();
    let mut r = Rng(seed);
    for i in (1..n).rev() {
        let j = r.below(i as u64) as usize; // j < i, never i: that is what makes it one cycle
        p.swap(i, j);
    }
    // `p` is now a cyclic arrangement; turn it into a successor table
    let mut next = vec![0u32; n];
    for i in 0..n {
        next[p[i] as usize] = p[(i + 1) % n];
    }
    next
}

/// True if following `next` from node 0 visits all `n` nodes before returning.
pub fn is_single_cycle(next: &[u32]) -> bool {
    let mut seen = 0usize;
    let mut at = 0u32;
    loop {
        at = next[at as usize];
        seen += 1;
        if at == 0 || seen > next.len() {
            break;
        }
    }
    seen == next.len()
}

pub struct Ring {
    nodes: Vec<Node>,
}

impl Ring {
    /// A ring that occupies `bytes` bytes (rounded down to whole lines, at least two).
    pub fn new(bytes: usize, seed: u64) -> Ring {
        let n = (bytes / 64).max(2);
        let next = single_cycle(n, seed);
        Ring { nodes: next.into_iter().map(|next| Node { next, _pad: [0; 60] }).collect() }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.nodes.len() * 64
    }

    /// Follows `steps` links from node 0 and returns where it ends, so the walk cannot be dropped.
    #[inline(never)]
    pub fn walk(&self, steps: usize) -> u32 {
        let mut at = 0u32;
        for _ in 0..steps {
            at = self.nodes[at as usize].next;
        }
        at
    }

    /// The successor table, for tests.
    pub fn successors(&self) -> Vec<u32> {
        self.nodes.iter().map(|n| n.next).collect()
    }
}

/// Reads capacity steps off a latency curve of `(bytes, ns per step)`. A step is a rise of at least `factor` over the
/// current plateau; the reported size is the last one that still ran at the lower plateau, which is the capacity of the
/// level that filled up.
pub fn find_steps(curve: &[(usize, f64)], factor: f64) -> Vec<usize> {
    let mut out = Vec::new();
    let Some(&(_, mut level)) = curve.first() else { return out };
    for w in curve.windows(2) {
        if w[1].1 > level * factor {
            out.push(w[0].0);
            level = w[1].1;
        } else {
            level = level.max(w[1].1); // a slow drift raises the plateau instead of counting as a step
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_permutation_is_one_cycle_for_many_sizes_and_seeds() {
        for n in [2usize, 3, 4, 10, 100, 1000, 4097] {
            for seed in 1..6 {
                let next = single_cycle(n, seed);
                assert!(is_single_cycle(&next), "n {n} seed {seed}");
                let mut sorted = next.clone();
                sorted.sort_unstable();
                assert!(sorted.iter().enumerate().all(|(i, &x)| x as usize == i), "a permutation: n {n}");
            }
        }
    }

    #[test]
    fn a_two_cycle_is_detected_as_not_one_cycle() {
        assert!(!is_single_cycle(&[1, 0, 3, 2]));
    }

    #[test]
    fn walking_n_steps_returns_to_the_start() {
        let r = Ring::new(64 * 1000, 7);
        assert_eq!(r.len(), 1000);
        assert_eq!(r.walk(1000), 0);
        assert_ne!(r.walk(999), 0);
        assert_eq!(r.bytes(), 64_000);
    }

    #[test]
    fn steps_are_found_on_a_synthetic_ladder() {
        let kb = |k: usize| k * 1024;
        let curve = vec![(kb(4), 1.0), (kb(16), 1.0), (kb(32), 1.1), (kb(64), 3.0), (kb(256), 3.1), (kb(1024), 3.2), (kb(4096), 12.0), (kb(65536), 80.0)];
        assert_eq!(find_steps(&curve, 1.5), vec![kb(32), kb(1024), kb(4096)]);
        assert!(find_steps(&[], 1.5).is_empty());
        assert!(find_steps(&[(1, 5.0), (2, 5.1), (4, 5.2)], 1.5).is_empty());
    }
}
