//! The static tree of `search` with any node size, for the question "how big should a node be on this machine?". A node
//! holds `K` keys (`4 * K` bytes), starts on a boundary of its own size (up to 16 KiB, so a node never straddles a line
//! or a page it did not need to), and each level stores the largest key of every node below. Two ways to search a node:
//! count the keys smaller than the query, 16 at a time with 4-lane vector compares (cost grows with `K`), or binary search
//! the node without branches (cost grows with `log K`, but each step waits for the last).
//!
//! The count is written with vector instructions on purpose. As a plain loop inlined into the descent, the compiler unrolled
//! the 16-key node into 16 scalar compares, each adding to the last: a chain that made throughput about 3 times worse than
//! the vector form and would have said "small nodes are slow" about the code generator, not about the node.

/// Largest alignment asked for: the 16 KiB page of Apple silicon.
const MAX_ALIGN: usize = 16 * 1024;

struct Level {
    buf: Vec<u32>,
    off: usize, // first aligned element of `buf`
    nodes: usize,
}

impl Level {
    /// `keys` cut into nodes of `K`, the last one padded with `u32::MAX`; at least one node, even for no keys.
    fn new<const K: usize>(keys: &[u32]) -> Level {
        let nodes = keys.len().div_ceil(K).max(1);
        let align = (K * 4).min(MAX_ALIGN);
        let mut buf = vec![u32::MAX; nodes * K + align / 4];
        // The heap block does not move when the `Vec` does, so the offset stays aligned.
        let off = buf.as_ptr().align_offset(align);
        buf[off..off + keys.len()].copy_from_slice(keys);
        Level { buf, off, nodes }
    }

    #[inline(always)]
    fn node<const K: usize>(&self, i: usize) -> &[u32; K] {
        self.buf[self.off + i * K..][..K].try_into().expect("a slice of K keys")
    }
}

/// The number of keys in `chunk` smaller than `x`, with the baseline vector instructions of the target so it always
/// inlines: NEON on AArch64, SSE2 on x86-64.
#[inline(always)]
fn count16(chunk: &[u32; 16], x: u32) -> usize {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: NEON is part of the AArch64 baseline, and `chunk` is 16 initialised u32, four loads of 4.
    unsafe {
        use std::arch::aarch64::*;
        let xv = vdupq_n_u32(x);
        let p = chunk.as_ptr();
        let a = vaddq_u32(vcltq_u32(vld1q_u32(p), xv), vcltq_u32(vld1q_u32(p.add(4)), xv));
        let b = vaddq_u32(vcltq_u32(vld1q_u32(p.add(8)), xv), vcltq_u32(vld1q_u32(p.add(12)), xv));
        // Each matching lane is all ones, which is -1: negate the sum.
        0u32.wrapping_sub(vaddvq_u32(vaddq_u32(a, b))) as usize
    }
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SSE2 is part of the x86-64 baseline, and each unaligned load reads 4 of the 16 u32 of `chunk`.
    unsafe {
        use std::arch::x86_64::*;
        // No unsigned compare: bias both sides by 2^31 and compare as signed.
        let bias = _mm_set1_epi32(i32::MIN);
        let xv = _mm_xor_si128(_mm_set1_epi32(x as i32), bias);
        let mut n = 0;
        for i in 0..4 {
            let k = _mm_xor_si128(_mm_loadu_si128(chunk.as_ptr().add(4 * i).cast()), bias);
            n += (_mm_movemask_ps(_mm_castsi128_ps(_mm_cmpgt_epi32(xv, k))) as u32).count_ones() as usize;
        }
        n
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    chunk.iter().map(|&k| (k < x) as usize).sum()
}

pub struct WideTree<const K: usize> {
    levels: Vec<Level>, // levels[0] = leaves, last = the root (one node)
    n: usize,
}

impl<const K: usize> WideTree<K> {
    pub fn build(sorted: &[u32]) -> Self {
        const { assert!(K.is_power_of_two() && K >= 16) };
        assert!(sorted.last().is_none_or(|&k| k < u32::MAX));
        let mut levels = vec![Level::new::<K>(sorted)];
        while levels.last().expect("at least the leaves").nodes > 1 {
            let below = levels.last().expect("at least the leaves");
            let maxes: Vec<u32> = (0..below.nodes).map(|i| below.node::<K>(i)[K - 1]).collect();
            levels.push(Level::new::<K>(&maxes));
        }
        WideTree { levels, n: sorted.len() }
    }

    pub fn height(&self) -> usize {
        self.levels.len()
    }

    #[inline(always)]
    fn descend(&self, x: u32, count: impl Fn(&[u32; K], u32) -> usize) -> Option<u32> {
        let mut block = 0usize;
        for (depth, level) in self.levels.iter().enumerate().rev() {
            let node = level.node::<K>(block);
            let c = count(node, x);
            if depth == 0 {
                let pos = block * K + c;
                return if c < K && pos < self.n { Some(node[c]) } else { None };
            }
            block = (block * K + c.min(K - 1)).min(self.levels[depth - 1].nodes - 1);
        }
        None
    }

    /// Each node is searched by counting every key below `x`: no branches and no dependency between keys.
    pub fn search_scan(&self, x: u32) -> Option<u32> {
        self.descend(x, |node, x| node.as_chunks::<16>().0.iter().map(|chunk| count16(chunk, x)).sum())
    }

    /// Each node is binary searched without branches: fewer lines touched in a large node, one after another.
    pub fn search_binary(&self, x: u32) -> Option<u32> {
        self.descend(x, |node, x| {
            let (mut base, mut len) = (0usize, K);
            while len > 1 {
                let half = len / 2;
                base = std::hint::select_unpredictable(node[base + half - 1] < x, base + half, base);
                len -= half;
            }
            base + (node[base] < x) as usize
        })
    }
}
