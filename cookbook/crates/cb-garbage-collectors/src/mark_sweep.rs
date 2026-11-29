//! Collector (a): stop-the-world MARK-SWEEP. Marking uses an explicit stack, not recursion, so a 100k-long list cannot
//! overflow the call stack. The sweep pass threads every dead object onto the arena's free list.

use crate::heap::{Arena, Color, Heap, NIL, Obj, Ref, View};

pub struct MarkSweep {
    a: Arena,
    stack: Vec<Ref>,
    since: usize,
    trigger: usize,
    pauses: Vec<usize>,
}

impl MarkSweep {
    /// An empty heap that collects after every 128 allocations.
    pub fn new() -> Self {
        MarkSweep {
            a: Arena::new(),
            stack: Vec::new(),
            since: 0,
            trigger: 128,
            pauses: Vec::new(),
        }
    }
    fn mark_from(&mut self, r: Ref) {
        if r != NIL && self.a.objs[r as usize].color == Color::White {
            self.a.objs[r as usize].color = Color::Black;
            self.stack.push(r);
        }
    }
}

impl Default for MarkSweep {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap for MarkSweep {
    fn name(&self) -> &'static str {
        "mark-sweep"
    }
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref {
        self.since += 1;
        self.a.alloc(Obj::new(tag, payload))
    }
    fn view(&self, r: Ref) -> Option<View> {
        self.a.get(r).map(View::of)
    }
    fn set_field(&mut self, r: Ref, i: usize, v: Ref) {
        self.a.objs[r as usize].fields[i] = v;
    }
    fn set_payload(&mut self, r: Ref, p: u64) {
        self.a.objs[r as usize].payload = p;
    }
    fn tick(&mut self, roots: &mut [Ref]) -> bool {
        if self.since < self.trigger {
            return false;
        }
        self.collect(roots);
        true
    }
    fn collect(&mut self, roots: &mut [Ref]) {
        for &r in roots.iter() {
            self.mark_from(r);
        }
        let mut marked = 0;
        // Marking uses an explicit stack: depth is bounded by heap size, not by the call stack.
        while let Some(r) = self.stack.pop() {
            marked += 1;
            let fs = self.a.objs[r as usize].fields;
            for f in fs {
                self.mark_from(f);
            }
        }
        for i in 0..self.a.objs.len() {
            let o = &mut self.a.objs[i];
            if !o.live {
                continue;
            }
            if o.color == Color::Black {
                o.color = Color::White; // reset for the next cycle
            } else {
                self.a.free(i as Ref);
            }
        }
        self.pauses.push(marked + self.a.objs.len());
        self.since = 0;
        self.trigger = self.a.live.max(128);
    }
    fn live_objects(&self) -> usize {
        self.a.live
    }
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String> {
        self.a.check(roots)?;
        if self
            .a
            .objs
            .iter()
            .any(|o| o.live && o.color != Color::White)
        {
            return Err("mark bit left set after sweep".into());
        }
        Ok(())
    }
    fn pauses(&self) -> &[usize] {
        &self.pauses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_cycle_is_freed_and_reachable_objects_stay_put() {
        let mut h = MarkSweep::new();
        let (a, b) = (h.alloc(0, 1), h.alloc(0, 2));
        let (x, y) = (h.alloc(1, 3), h.alloc(1, 4));
        h.set_field(a, 0, b);
        h.set_field(x, 0, y);
        h.set_field(y, 0, x);
        let mut roots = [a];
        h.collect(&mut roots);
        assert_eq!(roots, [a], "mark-sweep never moves an object");
        assert_eq!(h.live_objects(), 2);
        assert!(h.view(x).is_none() && h.view(y).is_none());
        assert_eq!(h.view(b).map(|v| v.payload), Some(2));
        assert!(h.check_invariants(&roots).is_ok());
    }

    #[test]
    fn a_collection_runs_only_when_the_allocation_trigger_is_reached() {
        let mut h = MarkSweep::new();
        let mut roots = [NIL];
        for i in 0..127 {
            h.alloc(0, i);
            assert!(!h.tick(&mut roots));
        }
        h.alloc(0, 127);
        assert!(
            h.tick(&mut roots),
            "the 128th allocation starts a collection"
        );
        assert_eq!(h.live_objects(), 0);
    }
}
