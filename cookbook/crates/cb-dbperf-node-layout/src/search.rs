//! Four searches over `u32` keys. All return `Some(smallest key >= x)` or `None`. Keys must be less than `u32::MAX`
//! (which pads the static tree) and distinct.

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

/// The node search the hand-written SIMD path uses on this machine.
pub fn simd_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "neon"
    } else if simd_available() {
        "avx2"
    } else {
        "portable"
    }
}

fn simd_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        cfg!(target_arch = "aarch64") // NEON is part of the AArch64 baseline
    }
}

/// Asks the CPU to start loading the line that holds `p`. A hint: it never faults and does nothing on targets without one.
#[inline(always)]
fn prefetch(p: *const u32) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch has no memory effect and is defined for any address.
    unsafe {
        _mm_prefetch(p as *const i8, _MM_HINT_T0)
    };
    #[cfg(target_arch = "aarch64")]
    // SAFETY: `prfm` is a hint: it cannot fault, writes nothing and changes no flags. The stable intrinsic does not exist
    // yet, so it is written as assembly.
    unsafe {
        std::arch::asm!("prfm pldl1keep, [{p}]", p = in(reg) p, options(nostack, preserves_flags, readonly))
    };
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let _ = p;
}

/// An assembly block that holds only a comment. The two arms need different comments, or the compiler merges them into one.
macro_rules! keep_branch {
    ($arm:literal) => {
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        // SAFETY: the block is a comment: it executes nothing, reads nothing and writes nothing.
        unsafe {
            std::arch::asm!($arm, options(nostack, preserves_flags))
        };
    };
}

/// The textbook binary search: compare, branch, keep one half. The branch is unpredictable on random queries. Written as
/// an ordinary `if`, the compiler turns it into conditional moves; a different comment-only assembly block in each arm is a
/// side effect it can neither run speculatively nor merge, so a real branch stays (read the assembly if you change this).
pub fn branchy(sorted: &[u32], x: u32) -> Option<u32> {
    let (mut lo, mut hi) = (0usize, sorted.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if sorted[mid] < x {
            keep_branch!("# below");
            lo = mid + 1;
        } else {
            keep_branch!("# not below");
            hi = mid;
        }
    }
    sorted.get(lo).copied()
}

/// Oracle: the sorted vector and `partition_point`.
pub fn oracle(sorted: &[u32], x: u32) -> Option<u32> {
    sorted.get(sorted.partition_point(|&k| k < x)).copied()
}

pub fn std_search(sorted: &[u32], x: u32) -> Option<u32> {
    match sorted.binary_search(&x) {
        Ok(i) => Some(sorted[i]),
        Err(i) => sorted.get(i).copied(),
    }
}

/// Branchless lower bound: a fixed number of steps, each a conditional move, so there is no branch to mispredict.
pub fn branchless(sorted: &[u32], x: u32) -> Option<u32> {
    let mut base = 0usize;
    let mut len = sorted.len();
    while len > 1 {
        let half = len / 2;
        // `base + half` is in bounds because len > 1.
        base += half & 0usize.wrapping_sub((sorted[base + half - 1] < x) as usize);
        len -= half;
    }
    // base is the first index whose predecessor < x (or 0); one more compare finishes it.
    if sorted.is_empty() {
        return None;
    }
    let i = base + (sorted[base] < x) as usize;
    sorted.get(i).copied()
}

/// The same loop with the bounds checks removed: `base + half - 1 < len` always holds inside the loop (checked by the tests
/// against the oracle and by the invariant `base + len <= sorted.len()`).
pub fn branchless_unchecked(sorted: &[u32], x: u32) -> Option<u32> {
    if sorted.is_empty() {
        return None;
    }
    let mut base = 0usize;
    let mut len = sorted.len();
    while len > 1 {
        let half = len / 2;
        // Invariant: base + len <= sorted.len(), so base + half - 1 < sorted.len().
        let probe = unsafe { *sorted.get_unchecked(base + half - 1) };
        base += half & 0usize.wrapping_sub((probe < x) as usize); // a mask, so the compiler has no branch to keep
        len -= half;
    }
    let i = base + (unsafe { *sorted.get_unchecked(base) } < x) as usize;
    sorted.get(i).copied()
}

/// Eytzinger layout: the sorted keys stored in breadth-first order of an implicit binary tree, index 1 the root, children
/// of `k` at `2k` and `2k+1`. The top levels share cache lines, so the first steps are always cached.
pub struct Eytzinger {
    a: Vec<u32>, // a[0] unused
    n: usize,
}

impl Eytzinger {
    pub fn build(sorted: &[u32]) -> Eytzinger {
        let mut e = Eytzinger { a: vec![0; sorted.len() + 1], n: sorted.len() };
        let mut i = 0;
        e.fill(sorted, &mut i, 1);
        e
    }
    fn fill(&mut self, sorted: &[u32], i: &mut usize, k: usize) {
        if k <= self.n {
            self.fill(sorted, i, 2 * k);
            self.a[k] = sorted[*i];
            *i += 1;
            self.fill(sorted, i, 2 * k + 1);
        }
    }
    /// With `prefetch` the search asks for the line four levels ahead (16 nodes of 4 bytes share one line: the
    /// great-grandchildren of `k` are at `16k..16k+15`).
    #[inline]
    pub fn search(&self, x: u32, prefetch: bool) -> Option<u32> {
        let (a, n) = (&self.a, self.n);
        let mut k = 1usize;
        while k <= n {
            if prefetch {
                self::prefetch(a.as_ptr().wrapping_add(16 * k));
            }
            k = 2 * k + (a[k] < x) as usize;
        }
        // Undo the trailing right-turns: the answer is the last node where we went left.
        k >>= (!k).trailing_zeros() + 1;
        if k == 0 { None } else { Some(a[k]) }
    }
}

/// Static B-tree: 16 keys per node, 64 bytes, aligned to a cache line. Level 0 is the sorted data padded with `u32::MAX`;
/// each higher level holds, for every 16-key block below, that block's largest key. One block is searched with one SIMD
/// compare, and one cache line is read per level.
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Node([u32; 16]);

pub struct STree {
    levels: Vec<Vec<Node>>, // levels[0] = leaves, last = the root (one node)
    n: usize,
    simd: bool,
}

impl STree {
    pub fn build(sorted: &[u32]) -> STree {
        assert!(sorted.last().map_or(true, |&k| k < u32::MAX));
        let mut cur: Vec<Node> = sorted.chunks(16).map(|c| {
            let mut n = Node([u32::MAX; 16]);
            n.0[..c.len()].copy_from_slice(c);
            n
        }).collect();
        if cur.is_empty() {
            cur.push(Node([u32::MAX; 16]));
        }
        let mut levels = vec![];
        while cur.len() > 1 {
            // The keys of the next level: the maximum of each block here (its last non-pad key; the final block's max is MAX
            // padding only if it is partly empty, which is fine: MAX is never < x).
            let maxes: Vec<u32> = cur.iter().map(|n| n.0[15]).collect();
            levels.push(cur);
            cur = maxes.chunks(16).map(|c| {
                let mut n = Node([u32::MAX; 16]);
                n.0[..c.len()].copy_from_slice(c);
                n
            }).collect();
        }
        levels.push(cur);
        STree { levels, n: sorted.len(), simd: simd_available() }
    }

    pub fn height(&self) -> usize {
        self.levels.len()
    }

    /// The number of keys in `node` smaller than `x`, portable: a loop over 16 lanes that the compiler vectorizes.
    #[inline(always)]
    fn count_less_portable(node: &Node, x: u32) -> usize {
        let mut c = 0;
        for &k in &node.0 {
            c += (k < x) as usize;
        }
        c
    }

    /// The same with AVX2. There is no unsigned compare, so both sides are biased by 2^31 and compared as signed.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn count_less_avx2(node: &Node, x: u32) -> usize {
        let bias = _mm256_set1_epi32(i32::MIN);
        let xv = _mm256_xor_si256(_mm256_set1_epi32(x as i32), bias);
        let p = node.0.as_ptr() as *const __m256i;
        let lo = _mm256_xor_si256(_mm256_load_si256(p), bias);
        let hi = _mm256_xor_si256(_mm256_load_si256(p.add(1)), bias);
        // key < x  <=>  x > key
        let m_lo = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpgt_epi32(xv, lo))) as u32;
        let m_hi = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpgt_epi32(xv, hi))) as u32;
        (m_lo.count_ones() + m_hi.count_ones()) as usize
    }

    /// The same with NEON: four registers of 4 keys. NEON has an unsigned compare, so no bias is needed; each lane that
    /// matches is all ones (-1), and there is no `movemask`, so the four masks are added and the lanes summed.
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    fn count_less_neon(node: &Node, x: u32) -> usize {
        // SAFETY: NEON is part of the AArch64 baseline, and `node.0` is 16 initialised u32, four loads of 4.
        unsafe {
            let xv = vdupq_n_u32(x);
            let p = node.0.as_ptr();
            let a = vcltq_u32(vld1q_u32(p), xv);
            let b = vcltq_u32(vld1q_u32(p.add(4)), xv);
            let c = vcltq_u32(vld1q_u32(p.add(8)), xv);
            let d = vcltq_u32(vld1q_u32(p.add(12)), xv);
            let sum = vaddq_u32(vaddq_u32(a, b), vaddq_u32(c, d));
            0u32.wrapping_sub(vaddvq_u32(sum)) as usize
        }
    }

    #[inline(always)]
    fn count(&self, node: &Node, x: u32, simd: bool) -> usize {
        if simd && self.simd {
            #[cfg(target_arch = "x86_64")]
            // SAFETY: `self.simd` is true only when the CPU reported AVX2.
            return unsafe { Self::count_less_avx2(node, x) };
            #[cfg(target_arch = "aarch64")]
            return Self::count_less_neon(node, x);
        }
        Self::count_less_portable(node, x)
    }

    /// `simd` selects the hand-written node search (AVX2 or NEON) when the CPU has it; otherwise the portable loop runs.
    pub fn search(&self, x: u32, simd: bool) -> Option<u32> {
        let mut block = 0usize;
        for (depth, level) in self.levels.iter().enumerate().rev() {
            let c = self.count(&level[block], x, simd);
            if depth == 0 {
                let pos = block * 16 + c;
                return if c < 16 && pos < self.n { Some(level[block].0[c]) } else { None };
            }
            // A query above every key can point past the last real child: clamp, and the leaf answers None.
            block = (block * 16 + c.min(15)).min(self.levels[depth - 1].len() - 1);
        }
        None
    }
}

/// Dependent-latency helper: makes each query depend on the previous answer without changing it.
#[inline(always)]
pub fn chain(x: u32, prev: Option<u32>, zero: u32) -> u32 {
    x.wrapping_add(prev.unwrap_or(0) & zero)
}
