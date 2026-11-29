//! Collector (e): REFERENCE COUNTING. Garbage is reclaimed at once (a cascade when the last reference goes), but cycles
//! leak by design. The backup cycle collector uses TRIAL DELETION, as CPython's `gc` module does: subtract internal
//! references, trace from what is still referenced from outside, and the rest is cyclic garbage.

use crate::heap::{Arena, Heap, NIL, Obj, Ref, View};

pub struct RefCount {
    a: Arena,
    cycle_gc: bool,
    since: usize,
    trigger: usize,
    pauses: Vec<usize>,
}

impl RefCount {
    /// An empty heap. `cycle_gc: false` never runs trial deletion on its own, so cyclic garbage stays until
    /// [`Heap::collect`].
    pub fn new(cycle_gc: bool) -> Self {
        RefCount {
            a: Arena::new(),
            cycle_gc,
            since: 0,
            trigger: 256,
            pauses: Vec::new(),
        }
    }
    fn inc(&mut self, r: Ref) {
        if r != NIL {
            self.a.objs[r as usize].rc += 1;
        }
    }
    /// Drop one reference; freeing cascades through children with an explicit worklist.
    fn dec(&mut self, r: Ref) {
        if r == NIL {
            return;
        }
        let mut freed = 0;
        let mut work = vec![r];
        while let Some(x) = work.pop() {
            let o = &mut self.a.objs[x as usize];
            o.rc -= 1;
            if o.rc == 0 {
                let fs = o.fields; // read before free() reuses field 0 as the free-list link
                self.a.free(x);
                freed += 1;
                work.extend(fs.into_iter().filter(|&f| f != NIL));
            }
        }
        if freed > 1 {
            self.pauses.push(freed); // a cascade is RC's only "pause"
        }
    }
}

impl Heap for RefCount {
    fn name(&self) -> &'static str {
        if self.cycle_gc {
            "refcount+cycle-gc"
        } else {
            "refcount (leaks cycles)"
        }
    }
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref {
        self.since += 1;
        self.a.alloc(Obj::new(tag, payload))
    }
    fn view(&self, r: Ref) -> Option<View> {
        self.a.get(r).map(View::of)
    }
    fn set_field(&mut self, r: Ref, i: usize, v: Ref) {
        self.inc(v); // increment first so storing the value already there cannot free it
        let old = std::mem::replace(&mut self.a.objs[r as usize].fields[i], v);
        self.dec(old);
    }
    fn set_payload(&mut self, r: Ref, p: u64) {
        self.a.objs[r as usize].payload = p;
    }
    fn set_root(&mut self, roots: &mut [Ref], slot: usize, v: Ref) {
        self.inc(v);
        let old = std::mem::replace(&mut roots[slot], v);
        self.dec(old);
    }
    fn tick(&mut self, roots: &mut [Ref]) -> bool {
        if !self.cycle_gc || self.since < self.trigger {
            return false;
        }
        self.collect(roots);
        true
    }
    /// Trial deletion (as in CPython's gc): subtract every heap-internal reference from the counts. Objects
    /// left with a positive count are held from outside (roots); trace from them; the untouched rest is
    /// cyclic garbage (including whatever hangs off it).
    fn collect(&mut self, _roots: &mut [Ref]) {
        let n = self.a.objs.len();
        let mut gc: Vec<i64> = self
            .a
            .objs
            .iter()
            .map(|o| if o.live { o.rc as i64 } else { 0 })
            .collect();
        for o in self.a.objs.iter().filter(|o| o.live) {
            for &f in o.fields.iter().filter(|&&f| f != NIL) {
                gc[f as usize] -= 1;
            }
        }
        let mut reach = vec![false; n];
        let mut stack: Vec<usize> = (0..n)
            .filter(|&i| self.a.objs[i].live && gc[i] > 0)
            .collect();
        for &i in &stack {
            reach[i] = true;
        }
        while let Some(x) = stack.pop() {
            for f in self.a.objs[x].fields {
                if f != NIL && !reach[f as usize] {
                    reach[f as usize] = true;
                    stack.push(f as usize);
                }
            }
        }
        let garbage: Vec<usize> = (0..n)
            .filter(|&i| self.a.objs[i].live && !reach[i])
            .collect();
        for &g in &garbage {
            for f in self.a.objs[g].fields {
                if f != NIL && reach[f as usize] {
                    self.a.objs[f as usize].rc -= 1; // garbage's references to survivors disappear with it
                }
            }
        }
        for &g in &garbage {
            self.a.free(g as Ref);
        }
        self.pauses.push(n + self.a.live);
        self.since = 0;
        self.trigger = (self.a.live * 2).max(256);
    }
    fn live_objects(&self) -> usize {
        self.a.live
    }
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String> {
        self.a.check(roots)?;
        let mut indeg = vec![0u32; self.a.objs.len()];
        for &r in roots.iter().filter(|&&r| r != NIL) {
            indeg[r as usize] += 1;
        }
        for o in self.a.objs.iter().filter(|o| o.live) {
            for &f in o.fields.iter().filter(|&&f| f != NIL) {
                indeg[f as usize] += 1;
            }
        }
        for (i, o) in self.a.objs.iter().enumerate().filter(|(_, o)| o.live) {
            if o.rc != indeg[i] {
                return Err(format!(
                    "object {i}: rc {} but in-degree {}",
                    o.rc, indeg[i]
                ));
            }
        }
        Ok(())
    }
    fn pauses(&self) -> &[usize] {
        &self.pauses
    }
    fn leaks_cycles(&self) -> bool {
        !self.cycle_gc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_the_last_reference_frees_a_whole_chain_at_once() {
        let mut h = RefCount::new(false);
        let mut roots = [NIL];
        let (a, b, c) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
        h.set_root(&mut roots, 0, a);
        h.set_field(a, 0, b);
        h.set_field(b, 0, c);
        assert_eq!(h.live_objects(), 3);
        h.set_root(&mut roots, 0, NIL);
        assert_eq!(h.live_objects(), 0, "the cascade needs no collection");
    }

    #[test]
    fn a_self_loop_leaks_until_trial_deletion() {
        let mut h = RefCount::new(false);
        let mut roots = [NIL];
        let a = h.alloc(0, 1);
        h.set_root(&mut roots, 0, a);
        h.set_field(a, 0, a);
        h.set_root(&mut roots, 0, NIL);
        assert_eq!(h.live_objects(), 1, "its own field keeps the count at 1");
        assert!(h.leaks_cycles());
        h.collect(&mut roots);
        assert_eq!(h.live_objects(), 0);
    }
}
