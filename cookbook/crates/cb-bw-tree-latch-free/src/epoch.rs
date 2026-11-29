//! Memory. Readers hold raw pointers into old chains, so a retired chain may be freed only when no reader can still see
//! it: a global epoch, a per-thread pinned-epoch slot, and per-thread garbage freed once the epoch is two ahead.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering::*};

use crate::TABLE_CAP;
use crate::chain::{Kind, Rec, rec};
use crate::tree::BwTree;

pub(crate) struct Retired(*mut Rec);
// SAFETY: a retired record is owned by whoever holds the list; it is only freed, never read, after retirement.
unsafe impl Send for Retired {}

/// Per-thread context: id, private garbage list.
pub struct Ctx {
    pub(crate) tid: usize,
    garbage: Vec<(u64, *mut Rec)>,
    ops: u32,
}

impl Ctx {
    /// The context of thread `tid` (below 16: the tree has one epoch slot per thread).
    pub fn new(tid: usize) -> Ctx {
        Ctx {
            tid,
            garbage: vec![],
            ops: 0,
        }
    }
}

pub(crate) struct Guard<'a>(&'a AtomicU64);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(0, SeqCst); // 0 = not pinned
    }
}

impl BwTree {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_rec(
        &self,
        kind: Kind,
        next: *mut Rec,
        level: u8,
        high: u64,
        right: u32,
        len: u32,
        size: u32,
    ) -> *mut Rec {
        self.st.allocs.fetch_add(1, Relaxed);
        self.st.peak_chain.fetch_max(len as u64, Relaxed);
        if let Kind::Base(v) = &kind {
            self.st.peak_base.fetch_max(v.len() as u64, Relaxed);
        }
        Box::into_raw(Box::new(Rec {
            kind,
            next,
            level,
            high,
            right,
            len,
            size,
        }))
    }
    /// Free ONE record that was never published or is past its grace period.
    pub(crate) fn free_rec(&self, p: *mut Rec) {
        self.st.frees.fetch_add(1, Relaxed);
        // SAFETY: `p` came from `Box::into_raw` in `new_rec` and is freed exactly once (unpublished, or past its epoch grace).
        drop(unsafe { Box::from_raw(p) });
    }
    pub(crate) fn alloc_pid(&self) -> u32 {
        let p = self.next_pid.fetch_add(1, Relaxed);
        assert!((p as usize) < TABLE_CAP, "mapping table exhausted");
        p
    }
    pub(crate) fn pin(&self, tid: usize) -> Guard<'_> {
        loop {
            let g = self.epoch.load(SeqCst);
            self.slots[tid].store(g, SeqCst);
            if self.epoch.load(SeqCst) == g {
                return Guard(&self.slots[tid]);
            }
        }
    }
    pub(crate) fn retire_chain(&self, ctx: &mut Ctx, head: *mut Rec) {
        let e = self.epoch.load(SeqCst);
        let mut p = head;
        while !p.is_null() {
            let nx = rec(p).next;
            ctx.garbage.push((e, p));
            self.st.retired.fetch_add(1, Relaxed);
            p = nx;
        }
    }
    /// Advance the epoch if every pinned thread has seen the current one, then free what is two epochs old.
    fn collect(&self, ctx: &mut Ctx) {
        let g = self.epoch.load(SeqCst);
        if self
            .slots
            .iter()
            .all(|s| matches!(s.load(SeqCst), 0) || s.load(SeqCst) == g)
        {
            let _ = self.epoch.compare_exchange(g, g + 1, SeqCst, SeqCst);
        }
        let g = self.epoch.load(SeqCst);
        let mut keep = vec![];
        for (e, p) in ctx.garbage.drain(..) {
            if e + 2 <= g {
                self.free_rec(p);
            } else {
                keep.push((e, p));
            }
        }
        ctx.garbage = keep;
    }
    pub(crate) fn tick(&self, ctx: &mut Ctx) {
        ctx.ops += 1;
        if ctx.ops.is_multiple_of(64) {
            self.collect(ctx);
        }
    }
    /// Thread exit: hand leftover garbage to the tree, which frees it at shutdown.
    pub fn drain(&self, ctx: &mut Ctx) {
        let mut o = self.orphans.lock().unwrap();
        o.extend(ctx.garbage.drain(..).map(|(_, p)| Retired(p)));
    }
    /// Frees every record still in the table and every orphan, and returns (allocated, freed): equal when nothing
    /// leaked or was freed twice. Call it once, after every thread has drained its context.
    pub fn shutdown(&mut self) -> (usize, usize) {
        for slot in &self.table {
            let mut p = slot.swap(null_mut(), Acquire);
            while !p.is_null() {
                let nx = rec(p).next;
                self.free_rec(p);
                p = nx;
            }
        }
        let orphans: Vec<Retired> = std::mem::take(&mut *self.orphans.lock().unwrap());
        for Retired(p) in orphans {
            self.free_rec(p);
        }
        (self.st.allocs.load(SeqCst), self.st.frees.load(SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;

    #[test]
    fn a_retired_record_is_freed_only_after_two_epochs() {
        let t = BwTree::new();
        let mut ctx = Ctx::new(0);
        let r = t.new_rec(Kind::Del(5), null_mut(), 0, crate::INF, crate::NIL, 1, 0);
        t.retire_chain(&mut ctx, r);
        let freed = || t.st.frees.load(SeqCst);
        t.collect(&mut ctx); // epoch 1 -> 2
        assert_eq!(
            freed(),
            0,
            "a reader pinned in the retire epoch may still see it"
        );
        t.collect(&mut ctx); // epoch 2 -> 3: two past the retire epoch
        assert_eq!(freed(), 1);
        assert!(ctx.garbage.is_empty());
    }

    #[test]
    fn a_pinned_reader_holds_the_epoch_back() {
        let t = BwTree::new();
        let mut ctx = Ctx::new(0);
        let g = t.pin(1); // another thread, pinned in epoch 1
        t.collect(&mut ctx);
        t.collect(&mut ctx);
        assert_eq!(
            t.epoch.load(SeqCst),
            2,
            "it may advance once, to the epoch the reader saw plus one, not further"
        );
        drop(g);
        t.collect(&mut ctx);
        assert_eq!(t.epoch.load(SeqCst), 3);
    }
}
