//! Structure modifications. Descending follows sibling links past splits the parent does not know yet, and helps finish
//! them. Consolidation replaces a whole chain with one CAS, by a fresh base or, if the page grew too big, by a split
//! delta over the new left half; the parent entry is posted after.

use std::ptr::null_mut;
use std::sync::atomic::Ordering::*;

use crate::chain::{Kind, Rec, rec};
use crate::epoch::Ctx;
use crate::tree::BwTree;
use crate::{CONSOL, INF, MAX_CHAIN, MAX_PAGE, NIL};

impl BwTree {
    /// Find the page at `target` level whose range contains `key`. Returns the PID and the head it validated.
    pub(crate) fn descend(&self, ctx: &mut Ctx, key: u64, target: u8) -> (u32, *mut Rec) {
        let mut pid = self.root.load(Acquire);
        let mut helped = NIL;
        loop {
            let head = self.table[pid as usize].load(Acquire);
            let h = rec(head);
            if key >= h.high {
                pid = h.right; // the page split: follow the sibling link; correct even before the parent knows
                continue;
            }
            if helped != pid && Self::find_split(h).is_some() {
                helped = pid;
                self.consolidate(ctx, pid); // posts the missing parent entry first, then drops the split delta
                continue;
            }
            if h.level == target {
                return (pid, head);
            }
            assert!(h.level > target);
            pid = Self::floor_child(h, key);
        }
    }

    /// Make sure the parent (or a new root) knows about the split of `pid` into `pid | right` at `sep`.
    fn ensure_index_entry(&self, ctx: &mut Ctx, pid: u32, level: u8, sep: u64, right: u32) {
        loop {
            if self.root.load(Acquire) == pid {
                let np = self.alloc_pid();
                let base = Kind::Base(vec![(0, pid as u64), (sep, right as u64)]);
                let r = self.new_rec(base, null_mut(), level + 1, INF, NIL, 1, 2);
                self.table[np as usize].store(r, Release);
                if self.root.compare_exchange(pid, np, AcqRel, Acquire).is_ok() {
                    self.st.root_splits.fetch_add(1, Relaxed);
                } else {
                    self.table[np as usize].store(null_mut(), Release);
                    self.free_rec(r);
                }
                return;
            }
            let root = self.root.load(Acquire);
            if root != pid && rec(self.table[root as usize].load(Acquire)).level == level {
                // `pid` is a right sibling of a root whose own split has no new root yet (its splitter is slow), so there
                // is no parent level to descend to. Finish the root's split first, then retry.
                self.st.root_helps.fetch_add(1, Relaxed);
                self.consolidate(ctx, root);
                continue;
            }
            let (ppid, phead) = self.descend(ctx, sep, level + 1);
            let h = rec(phead);
            if Self::has_entry(h, sep) {
                return;
            }
            if h.len >= MAX_CHAIN {
                self.force_consolidate(ctx, ppid);
                continue;
            }
            let d = self.new_rec(
                Kind::Ins(sep, right as u64),
                phead,
                h.level,
                h.high,
                h.right,
                h.len + 1,
                h.size + 1,
            );
            if self.table[ppid as usize]
                .compare_exchange(phead, d, AcqRel, Acquire)
                .is_ok()
            {
                self.st.index_posts.fetch_add(1, Relaxed);
                self.try_consolidate(ctx, ppid, h.len + 1);
                return;
            }
            self.st.cas_failures.fetch_add(1, Relaxed);
            self.free_rec(d); // unpublished: free just this record, not the chain it pointed at
        }
    }

    /// Optional consolidation after an append. It may lose its CAS to a faster writer; that is fine because of MAX_CHAIN.
    pub(crate) fn try_consolidate(&self, ctx: &mut Ctx, pid: u32, chain_len: u32) {
        if chain_len >= CONSOL && !self.starve_consolidators {
            self.consolidate(ctx, pid);
        }
    }

    /// Mandatory consolidation of a full chain. Every writer must come here instead of appending, so the head of a full
    /// page can only be replaced by a consolidation: at least one of the competing consolidators wins its CAS.
    pub(crate) fn force_consolidate(&self, ctx: &mut Ctx, pid: u32) {
        self.st.forced_consolidations.fetch_add(1, Relaxed);
        self.consolidate(ctx, pid);
    }

    /// Replace the whole chain of `pid` with ONE CAS: by a fresh base, or, if the page became too big, by a Split delta
    /// over the new left half. Doing the split in the same CAS matters: a separate "consolidate, then split" CAS can keep
    /// losing to writers, and the page then grows without bound.
    fn consolidate(&self, ctx: &mut Ctx, pid: u32) {
        let head = self.table[pid as usize].load(Acquire);
        let h = rec(head);
        if h.len == 1 {
            return; // already a bare base; replacing it would only make concurrent appends fail
        }
        if let Some((sep, right)) = Self::find_split(h) {
            // Never drop a split delta before the parent has the entry (it is the only record of step 2).
            self.ensure_index_entry(ctx, pid, h.level, sep, right);
        }
        let mut entries = Self::materialize(h);
        if entries.len() > MAX_PAGE {
            self.consolidate_and_split(ctx, pid, head, entries);
            return;
        }
        entries.shrink_to_fit();
        let n = entries.len() as u32;
        let nb = self.new_rec(
            Kind::Base(entries),
            null_mut(),
            h.level,
            h.high,
            h.right,
            1,
            n,
        );
        if self.table[pid as usize]
            .compare_exchange(head, nb, AcqRel, Acquire)
            .is_ok()
        {
            self.st.consolidations.fetch_add(1, Relaxed);
            self.retire_chain(ctx, head);
        } else {
            self.st.cas_failures.fetch_add(1, Relaxed);
            self.free_rec(nb);
        }
    }

    /// Step 1 of a split: build both halves, then CAS `Split delta -> left base` over the old chain.
    fn consolidate_and_split(
        &self,
        ctx: &mut Ctx,
        pid: u32,
        head: *mut Rec,
        mut left: Vec<(u64, u64)>,
    ) {
        let h = rec(head);
        let upper = left.split_off(left.len() / 2);
        let (sep, mid, rest) = (upper[0].0, left.len() as u32, upper.len() as u32);
        let rpid = self.alloc_pid();
        let right = self.new_rec(
            Kind::Base(upper),
            null_mut(),
            h.level,
            h.high,
            h.right,
            1,
            rest,
        );
        self.table[rpid as usize].store(right, Release); // published before the split delta can point at it
        let base = self.new_rec(Kind::Base(left), null_mut(), h.level, sep, rpid, 1, mid);
        let sp = self.new_rec(Kind::Split(sep, rpid), base, h.level, sep, rpid, 2, mid);
        if self.table[pid as usize]
            .compare_exchange(head, sp, AcqRel, Acquire)
            .is_ok()
        {
            self.st.consolidations.fetch_add(1, Relaxed);
            let ctr = if h.level == 0 {
                &self.st.leaf_splits
            } else {
                &self.st.inner_splits
            };
            ctr.fetch_add(1, Relaxed);
            self.retire_chain(ctx, head);
            if !self.stall_splitters {
                self.consolidate(ctx, pid); // step 2 (parent entry) happens inside, then the delta is folded away
            }
        } else {
            self.st.cas_failures.fetch_add(1, Relaxed);
            self.table[rpid as usize].store(null_mut(), Release);
            self.free_rec(right);
            self.free_rec(base);
            self.free_rec(sp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;

    #[test]
    fn a_long_chain_is_consolidated_into_one_base() {
        let mut t = BwTree::new();
        let mut ctx = Ctx::new(0);
        // The base counts as one record, so the (CONSOL - 1)-th delta makes a chain of CONSOL.
        for k in 0..CONSOL as u64 - 1 {
            t.upsert(&mut ctx, k, k);
        }
        let head = rec(t.table[t.root.load(SeqCst) as usize].load(SeqCst));
        assert_eq!(head.len, 1, "a chain of CONSOL records was consolidated");
        assert!(matches!(head.kind, Kind::Base(ref v) if v.len() == CONSOL as usize - 1));
        t.drain(&mut ctx);
        t.shutdown();
    }

    #[test]
    fn an_overfull_page_splits_and_the_parent_learns_the_separator() {
        let mut t = BwTree::new();
        let mut ctx = Ctx::new(0);
        // Pages split when a consolidation finds more than MAX_PAGE entries: 200 keys make several leaves.
        for k in 0..200 {
            t.upsert(&mut ctx, k, k);
        }
        assert!(t.st.leaf_splits.load(SeqCst) >= 200 / MAX_PAGE);
        assert_eq!(
            (t.st.root_splits.load(SeqCst), t.height()),
            (1, 2),
            "one new root over the leaves"
        );
        assert_eq!(
            t.st.index_posts.load(SeqCst),
            t.st.leaf_splits.load(SeqCst) - 1,
            "the first split made the root"
        );
        for k in 0..200 {
            assert_eq!(t.get(&mut ctx, k), Some(k));
        }
        t.drain(&mut ctx);
        let (a, f) = t.shutdown();
        assert_eq!(a, f);
    }
}
