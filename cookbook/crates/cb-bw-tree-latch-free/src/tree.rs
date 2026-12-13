//! The tree: a mapping table from page id to the head of that page's chain, and the public operations. A write builds a
//! delta over the head it saw and installs it with ONE compare-and-swap on the table slot; that CAS is where it takes
//! effect.

use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

use crate::chain::{Kind, Rec, rec};
use crate::epoch::{Ctx, Retired};
use crate::{INF, MAX_CHAIN, MAX_PAGE, MAX_THREADS, NIL, TABLE_CAP};

#[derive(Default)]
pub(crate) struct Stats {
    pub(crate) allocs: AtomicUsize,
    pub(crate) frees: AtomicUsize,
    pub(crate) retired: AtomicUsize,
    pub(crate) consolidations: AtomicUsize,
    pub(crate) leaf_splits: AtomicUsize,
    pub(crate) inner_splits: AtomicUsize,
    pub(crate) root_splits: AtomicUsize,
    pub(crate) index_posts: AtomicUsize,
    pub(crate) cas_failures: AtomicUsize,
    pub(crate) forced_consolidations: AtomicUsize,
    pub(crate) root_helps: AtomicUsize,
    pub(crate) peak_chain: AtomicU64, // longest chain ever built (tracked at allocation, so no schedule can hide it)
    pub(crate) peak_base: AtomicU64,  // largest base page ever built
    chain_sum: AtomicU64,
    chain_samples: AtomicU64,
    chain_max: AtomicU64,
}

/// The tree. Share it by reference between threads; give every thread its own [`Ctx`] with a distinct id below 16.
pub struct BwTree {
    pub(crate) table: Vec<AtomicPtr<Rec>>,
    pub(crate) next_pid: AtomicU32,
    pub(crate) root: AtomicU32,
    pub(crate) epoch: AtomicU64,
    pub(crate) slots: Vec<AtomicU64>,
    pub(crate) orphans: Mutex<Vec<Retired>>,
    pub(crate) st: Stats,
    /// Test hook: every OPTIONAL consolidation "loses the race" (the worst possible schedule for chain length).
    pub(crate) starve_consolidators: bool,
    /// Test hook: the splitting thread is "descheduled" between split step 1 and step 2; only helpers can finish.
    pub(crate) stall_splitters: bool,
}

impl BwTree {
    /// An empty tree: one empty leaf, which is also the root.
    pub fn new() -> BwTree {
        let t = BwTree {
            table: (0..TABLE_CAP).map(|_| AtomicPtr::new(null_mut())).collect(),
            next_pid: AtomicU32::new(1),
            root: AtomicU32::new(0),
            epoch: AtomicU64::new(1),
            slots: (0..MAX_THREADS).map(|_| AtomicU64::new(0)).collect(),
            orphans: Mutex::new(vec![]),
            st: Stats::default(),
            starve_consolidators: false,
            stall_splitters: false,
        };
        let base = t.new_rec(Kind::Base(vec![]), null_mut(), 0, INF, NIL, 1, 0);
        t.table[0].store(base, Release);
        t
    }

    /// A tree with the test hooks set: the checks use them to replay the two worst schedules deterministically.
    pub(crate) fn with_test_hooks(starve_consolidators: bool, stall_splitters: bool) -> BwTree {
        BwTree {
            starve_consolidators,
            stall_splitters,
            ..BwTree::new()
        }
    }

    // ---- public operations -------------------------------------------------------------------------------------------
    fn sample(&self, h: &Rec) {
        self.st.chain_sum.fetch_add(h.len as u64, Relaxed);
        self.st.chain_samples.fetch_add(1, Relaxed);
        self.st.chain_max.fetch_max(h.len as u64, Relaxed);
    }

    /// The value of `key`, if any.
    pub fn get(&self, ctx: &mut Ctx, key: u64) -> Option<u64> {
        let g = self.pin(ctx.tid);
        let (_, head) = self.descend(ctx, key, 0);
        let h = rec(head);
        self.sample(h);
        let r = Self::chain_get(h, key);
        drop(g);
        self.tick(ctx);
        r
    }

    /// Insert or update; returns the previous value. Linearizes at the successful CAS.
    pub fn upsert(&self, ctx: &mut Ctx, key: u64, val: u64) -> Option<u64> {
        assert!(key < INF);
        let g = self.pin(ctx.tid);
        let r = loop {
            let (pid, head) = self.descend(ctx, key, 0);
            let h = rec(head);
            if h.len >= MAX_CHAIN {
                self.force_consolidate(ctx, pid);
                continue;
            }
            let cur = Self::chain_get(h, key);
            let d = self.new_rec(
                Kind::Ins(key, val),
                head,
                0,
                h.high,
                h.right,
                h.len + 1,
                h.size + 1,
            );
            if self.table[pid as usize]
                .compare_exchange(head, d, AcqRel, Acquire)
                .is_ok()
            {
                self.sample(rec(d));
                self.try_consolidate(ctx, pid, h.len + 1);
                break cur;
            }
            self.st.cas_failures.fetch_add(1, Relaxed);
            self.free_rec(d);
        };
        drop(g);
        self.tick(ctx);
        r
    }

    /// Delete; returns the removed value. A miss linearizes at the head load and needs no CAS.
    pub fn remove(&self, ctx: &mut Ctx, key: u64) -> Option<u64> {
        let g = self.pin(ctx.tid);
        let r = loop {
            let (pid, head) = self.descend(ctx, key, 0);
            let h = rec(head);
            let Some(cur) = Self::chain_get(h, key) else {
                break None;
            };
            if h.len >= MAX_CHAIN {
                self.force_consolidate(ctx, pid);
                continue;
            }
            let d = self.new_rec(
                Kind::Del(key),
                head,
                0,
                h.high,
                h.right,
                h.len + 1,
                h.size.saturating_sub(1),
            );
            if self.table[pid as usize]
                .compare_exchange(head, d, AcqRel, Acquire)
                .is_ok()
            {
                self.sample(rec(d));
                self.try_consolidate(ctx, pid, h.len + 1);
                break Some(cur);
            }
            self.st.cas_failures.fetch_add(1, Relaxed);
            self.free_rec(d);
        };
        drop(g);
        self.tick(ctx);
        r
    }

    /// Quiescent: walk the leaf level along sibling links, checking page ranges are contiguous, ordered and cover everything.
    pub fn scan_all(&self, ctx: &mut Ctx) -> (Vec<(u64, u64)>, usize) {
        let _g = self.pin(ctx.tid);
        let (mut pid, _) = self.descend(ctx, 0, 0);
        let (mut out, mut pages, mut low) = (vec![], 0, 0u64);
        loop {
            let h = rec(self.table[pid as usize].load(Acquire));
            assert!(Self::find_split(h).is_none() || h.right != NIL);
            for (k, v) in Self::materialize(h) {
                assert!(
                    k >= low && k < h.high,
                    "key {k} outside page range [{low}, {})",
                    h.high
                );
                assert!(
                    out.last().is_none_or(|l: &(u64, u64)| l.0 < k),
                    "leaf level must be strictly ordered"
                );
                out.push((k, v));
            }
            pages += 1;
            if h.right == NIL {
                assert_eq!(h.high, INF);
                break;
            }
            low = h.high;
            pid = h.right;
        }
        (out, pages)
    }
    /// Levels from the root down to the leaves.
    pub fn height(&self) -> u8 {
        rec(self.table[self.root.load(Acquire) as usize].load(Acquire)).level + 1
    }
    /// Schedule-independent: these bounds are what keeps every operation cheap, however unlucky the thread timing is.
    pub(crate) fn assert_bounds(&self) {
        let (chain, base) = (
            self.st.peak_chain.load(SeqCst),
            self.st.peak_base.load(SeqCst),
        );
        assert!(
            chain <= MAX_CHAIN as u64,
            "delta chain reached {chain} records (limit {MAX_CHAIN}): consolidators starved"
        );
        assert!(
            base <= MAX_PAGE as u64,
            "base page reached {base} entries (limit {MAX_PAGE}): splits starved"
        );
    }
    pub(crate) fn report(&self, label: &str) {
        let s = &self.st;
        let n = s.chain_samples.load(Relaxed).max(1) as f64;
        println!(
            "  [{label}] height {} pages {} | consolidations {} leaf splits {} inner splits {} root splits {} index posts {} | chain len avg {:.2} max {} | forced consolidations {} | peak page {} | CAS failures {} | retired {} records",
            self.height(),
            self.next_pid.load(Relaxed),
            s.consolidations.load(Relaxed),
            s.leaf_splits.load(Relaxed),
            s.inner_splits.load(Relaxed),
            s.root_splits.load(Relaxed),
            s.index_posts.load(Relaxed),
            s.chain_sum.load(Relaxed) as f64 / n,
            s.peak_chain.load(Relaxed),
            s.forced_consolidations.load(Relaxed),
            s.peak_base.load(Relaxed),
            s.cas_failures.load(Relaxed),
            s.retired.load(Relaxed)
        );
    }
}

impl Default for BwTree {
    fn default() -> BwTree {
        BwTree::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_and_remove_return_what_was_there() {
        let mut t = BwTree::new();
        let mut ctx = Ctx::new(0);
        assert_eq!(t.upsert(&mut ctx, 4, 40), None);
        assert_eq!(t.upsert(&mut ctx, 4, 41), Some(40));
        assert_eq!(t.remove(&mut ctx, 4), Some(41));
        assert_eq!(t.remove(&mut ctx, 4), None);
        assert_eq!(t.get(&mut ctx, 4), None);
        t.drain(&mut ctx);
        let (a, f) = t.shutdown();
        assert_eq!(a, f);
    }

    #[test]
    fn the_leaf_scan_is_ordered_across_many_pages() {
        let mut t = BwTree::new();
        let mut ctx = Ctx::new(0);
        for k in (0..2000).rev() {
            t.upsert(&mut ctx, k * 3, k);
        }
        let (all, pages) = t.scan_all(&mut ctx);
        assert_eq!(all.len(), 2000);
        assert!(all.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(pages > 2000 / MAX_PAGE && t.height() >= 2);
        t.assert_bounds();
        t.drain(&mut ctx);
        let (a, f) = t.shutdown();
        assert_eq!(a, f);
    }
}
