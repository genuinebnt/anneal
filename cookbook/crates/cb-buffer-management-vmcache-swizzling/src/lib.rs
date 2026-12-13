//! RECIPE 855 (database): modern buffer management: pointer swizzling + cooling FIFO (LeanStore), page-state words + optimistic latches (vmcache)
//! LEVEL: advanced
//! Use in: storage engines and caches that must be as fast as an in-memory structure while the data is bigger than RAM.   Run: cargo run --release -p cb-buffer-management-vmcache-swizzling
//!
//! `buffer_pool_clock` (recipe 173) is the CLASSIC design: every page access goes `page_id -> hash table -> frame`, then pins
//! the frame. With everything cached that translation (plus its latch and the pin counter, both written by every reader) is
//! pure overhead and a scalability bottleneck. Two modern answers:
//! PART A, POINTER SWIZZLING (LeanStore; also used by Umbra). A child reference in a B+tree node is a SWIP: one word that holds
//! EITHER the child's page id (unswizzled) OR a direct reference to the frame that caches it (swizzled; here a tagged frame
//! index, in a real engine a pointer). A hot traversal follows swips and never touches a hash table.
//!   * ONE PARENT: evicting a page means finding the swip that points at it and turning it back into a page id. So every page
//!     must have exactly ONE referencing swip and know where it is. Consequences: no B-link sibling pointers (range scans
//!     re-descend using the parent's separator as the next start key), and no general graphs or shared pages.
//!   * BOTTOM-UP: a page may only start leaving memory if none of its children is swizzled (otherwise its disk image would
//!     contain a memory address). Writing a swizzled swip to disk is asserted against.
//!   * COOLING STAGE instead of LRU bookkeeping on every hit: now and then pick a RANDOM hot page, UNSWIZZLE its parent's swip
//!     and append it to a FIFO. It stays resident. If it is touched again before reaching the end of the FIFO it is found in a
//!     small table (a "rescue": no I/O) and swizzled again, otherwise it is evicted. Hot pages pay nothing; replacement
//!     state is only updated for pages that are already suspected to be cold. It approximates LRU (second chance).
//! PART B, VMCACHE. Reserve a huge VIRTUAL region and use `base + pid * PAGE` as the pointer: the MMU does the translation, so
//! page ids work for any data structure (no one-parent rule). The DBMS still decides what is resident: one 64-bit STATE WORD
//! per page = 8 bits of state | 56 bits of VERSION; it faults a page in with `pread` and drops it with `madvise(DONTNEED)`.
//!   states: 0 Unlocked, 1..=252 Shared(n readers), 253 Locked (exclusive), 254 Marked (clock candidate), 255 Evicted.
//!   * OPTIMISTIC LATCH: a reader writes NOTHING. Read the word, read the data, read the word again; if it changed, retry. Every
//!     exclusive unlock and every eviction bumps the version, so a reader can never accept data that was modified or dropped.
//!   * CLOCK on the state word: first sweep Unlocked -> Marked; any access clears the mark; a page still Marked on the next
//!     visit is locked, written back if dirty, dropped, and published as Evicted with a new version.
//! WHAT IS SIMULATED: std has no mmap. The "virtual region" is an array with one slot per pid, `madvise` overwrites the slot
//! with POISON (so a reader that wrongly accepted it would fail its checksum), and the physical budget is `capacity` resident
//! slots. Page words are `AtomicU64` with relaxed accesses plus fences: that keeps the seqlock race free of undefined
//! behaviour in safe Rust (a plain `&[u8]` read racing a write would be UB). Not modelled: TLB shootdowns, the cost that
//! vmcache's `exmap` kernel module attacks.
//! VERIFICATION: Part A runs random lookups / updates / range scans against a `BTreeMap` oracle at several memory sizes, checking
//! all swizzling invariants, next to a hash-table + CLOCK pool over the same tree. Part B: deterministic interleavings (a write
//! or eviction in the middle of an optimistic read must be rejected; a shared-locked page must survive any eviction pressure),
//! then 5 runs of 8 threads: per-page checksums, no lost update, and no eviction of a locked page.
//! COMMON USES: LeanStore, Umbra (variable-size pages with swizzling), the vmcache/exmap research line, and the same ideas in
//! caches that swap object references between "id" and "pointer" (ORMs, object stores). Seqlocks: Linux kernel time reads.
//! Read: https://db.in.tum.de/~leis/papers/leanstore.pdf (Leis et al., "LeanStore: In-Memory Data Management beyond Main
//! Memory"), https://db.in.tum.de/~freitag/papers/p29-neumann-cidr20.pdf (Neumann, Freitag, "Umbra"),
//! https://www.cs.cit.tum.de/fileadmin/w00cfj/dis/_my_direct_uploads/vmcache.pdf (Leis et al., virtual-memory assisted buffer management).
//!
//! TRY NEXT:
//!   - [S] Set the cooling fraction to 1% and then 50% and predict rescues vs misses before running.
//!   - [S] Delete the re-check of the state word in `optimistic_read` and run: which deterministic test fails?
//!   - [M] Add leaf splits to Part A. Which swips and parent back-references move, and in which order must frames be allocated so none of the pages involved can be evicted mid-split?
//!   - [M] Add optimistic lock COUPLING over two vmcache pages (directory page -> data page): after reading the child, re-validate the parent. Write the interleaving that breaks without it.
//!   - [A] PROJECT: back Part B with real `mmap`/`madvise` through the ffi recipes and measure optimistic-read throughput against a `RwLock<HashMap>` page table at 1, 4 and 8 threads.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Reading order: Part A (the pages, the shared tree code, the swizzling pool, the hash-table baseline), then Part B
// (the state word, the cache), then the checks. The two parts share nothing but the seeded generator below.
pub mod checks;
mod swizzling; // Part A: pointer swizzling in a B+tree, with a cooling FIFO (LeanStore)
mod vmcache; // Part B: page-state words and optimistic latches over a virtual region

pub use swizzling::{
    Disk, HashPool, Node, Pool, PoolStats, Swip, SwizzlePool, build_tree, get, scan, update,
};
pub use vmcache::{PageData, VmCache, verify_page};

/// The seeded generator (xorshift64): the cooling pool's random victim choice and every workload draw from it.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pm(&mut self, p: u64) -> bool {
        self.below(1000) < p
    }
}
