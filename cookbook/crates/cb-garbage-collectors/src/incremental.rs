//! Collector (b): TRI-COLOUR INCREMENTAL marking (white = unvisited, grey = queued, black = scanned), done in small
//! slices between mutator steps. Dijkstra's INSERTION WRITE BARRIER shades the target of every pointer store, so a
//! black object never points at a white one. Roots are re-scanned at the end, because stack writes carry no barrier.
//! With the barrier off, a reachable object can be freed: `checks::scenarios` shows that schedule.

use crate::heap::{Arena, Color, Heap, NIL, Obj, Ref, View};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Marking,
    Sweeping(usize),
}

pub struct Incremental {
    a: Arena,
    barrier: bool,
    phase: Phase,
    grey: Vec<Ref>,
    since: usize,
    trigger: usize,
    budget: usize,
    pauses: Vec<usize>,
}

impl Incremental {
    /// An empty heap. `barrier: false` switches the insertion barrier off, to show the lost-object bug.
    pub fn new(barrier: bool) -> Self {
        Incremental {
            a: Arena::new(),
            barrier,
            phase: Phase::Idle,
            grey: Vec::new(),
            since: 0,
            trigger: 128,
            budget: 8,
            pauses: Vec::new(),
        }
    }
    /// white -> grey: queue for scanning.
    fn shade(&mut self, r: Ref) {
        if r != NIL && self.a.objs[r as usize].color == Color::White {
            self.a.objs[r as usize].color = Color::Grey;
            self.grey.push(r);
        }
    }
    pub(crate) fn begin(&mut self, roots: &[Ref]) {
        self.phase = Phase::Marking;
        for &r in roots {
            self.shade(r);
        }
        self.pauses.push(roots.len());
    }
    /// Scan up to `n` grey objects (grey -> black). This is one bounded increment of marking.
    pub(crate) fn mark_step(&mut self, n: usize) -> usize {
        let mut done = 0;
        while done < n {
            let Some(r) = self.grey.pop() else { break };
            let fs = self.a.objs[r as usize].fields;
            for f in fs {
                self.shade(f);
            }
            self.a.objs[r as usize].color = Color::Black;
            done += 1;
        }
        done
    }
    /// Termination: stack writes are unbarriered, so re-scan roots, then drain everything grey.
    pub(crate) fn finish_mark(&mut self, roots: &[Ref]) -> usize {
        for &r in roots {
            self.shade(r);
        }
        let n = self.mark_step(usize::MAX);
        self.phase = Phase::Sweeping(0);
        n + roots.len()
    }
    /// Sweep up to `n` slots; returns true when the sweep is complete.
    pub(crate) fn sweep_step(&mut self, n: usize) -> bool {
        let Phase::Sweeping(mut cur) = self.phase else {
            return true;
        };
        for _ in 0..n {
            if cur >= self.a.objs.len() {
                break;
            }
            let o = &mut self.a.objs[cur];
            if o.live {
                if o.color == Color::White {
                    self.a.free(cur as Ref);
                } else {
                    o.color = Color::White;
                }
            }
            cur += 1;
        }
        if cur >= self.a.objs.len() {
            self.phase = Phase::Idle;
            self.since = 0;
            self.trigger = self.a.live.max(128);
            true
        } else {
            self.phase = Phase::Sweeping(cur);
            false
        }
    }
}

impl Heap for Incremental {
    fn name(&self) -> &'static str {
        if self.barrier {
            "incremental+barrier"
        } else {
            "incremental NO barrier"
        }
    }
    fn alloc(&mut self, tag: u8, payload: u64) -> Ref {
        self.since += 1;
        let r = self.a.alloc(Obj::new(tag, payload));
        // Allocate black while marking (a new object must not be freed by this cycle) and, during the sweep,
        // black only if the sweep cursor has not reached its slot yet (the sweep will reset it to white).
        let black = match self.phase {
            Phase::Idle => false,
            Phase::Marking => true,
            Phase::Sweeping(cur) => (r as usize) >= cur,
        };
        if black {
            self.a.objs[r as usize].color = Color::Black;
        }
        r
    }
    fn view(&self, r: Ref) -> Option<View> {
        self.a.get(r).map(View::of)
    }
    fn set_field(&mut self, r: Ref, i: usize, v: Ref) {
        if self.barrier && self.phase == Phase::Marking {
            self.shade(v); // Dijkstra insertion barrier: never let a black object point at a white one
        }
        self.a.objs[r as usize].fields[i] = v;
    }
    fn set_payload(&mut self, r: Ref, p: u64) {
        self.a.objs[r as usize].payload = p;
    }
    fn tick(&mut self, roots: &mut [Ref]) -> bool {
        match self.phase {
            Phase::Idle => {
                if self.since >= self.trigger {
                    self.begin(roots);
                }
                false
            }
            Phase::Marking => {
                let n = self.mark_step(self.budget);
                self.pauses.push(n);
                if self.grey.is_empty() {
                    let n = self.finish_mark(roots);
                    self.pauses.push(n);
                }
                false
            }
            Phase::Sweeping(_) => {
                self.pauses.push(self.budget * 4);
                self.sweep_step(self.budget * 4)
            }
        }
    }
    fn settle(&mut self, roots: &mut [Ref]) {
        if self.phase == Phase::Marking {
            self.finish_mark(roots);
        }
        self.sweep_step(usize::MAX);
    }
    fn collect(&mut self, roots: &mut [Ref]) {
        if self.phase == Phase::Idle {
            self.begin(roots);
        }
        let n = if self.phase == Phase::Marking {
            self.finish_mark(roots)
        } else {
            0
        };
        self.sweep_step(usize::MAX);
        self.pauses.push(n + self.a.objs.len());
    }
    fn live_objects(&self) -> usize {
        self.a.live
    }
    fn check_invariants(&self, roots: &[Ref]) -> Result<(), String> {
        self.a.check(roots)?;
        let live = self.a.objs.iter().filter(|o| o.live);
        match self.phase {
            Phase::Idle if live.clone().any(|o| o.color != Color::White) => {
                Err("non-white object while idle".into())
            }
            Phase::Marking => {
                // The strong tri-colour invariant: no black object points at a white one.
                for o in live.filter(|o| o.color == Color::Black) {
                    if o.fields
                        .iter()
                        .any(|&f| f != NIL && self.a.objs[f as usize].color == Color::White)
                    {
                        return Err("tri-colour invariant broken: black -> white".into());
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn pauses(&self) -> &[usize] {
        &self.pauses
    }
    fn exact_after_tick(&self) -> bool {
        false // objects that died during the cycle float until the next one
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_barrier_shades_a_white_object_stored_into_a_black_one() {
        for barrier in [true, false] {
            let mut h = Incremental::new(barrier);
            let (a, c) = (h.alloc(0, 1), h.alloc(0, 2));
            let roots = [a];
            h.begin(&roots);
            assert_eq!(h.mark_step(1), 1);
            assert_eq!(h.a.objs[a as usize].color, Color::Black);
            h.set_field(a, 0, c);
            let want = if barrier { Color::Grey } else { Color::White };
            assert_eq!(h.a.objs[c as usize].color, want, "barrier {barrier}");
        }
    }

    #[test]
    fn marking_runs_in_bounded_slices() {
        let mut h = Incremental::new(true);
        let mut head = NIL;
        for i in 0..20 {
            let n = h.alloc(0, i);
            h.set_field(n, 0, head);
            head = n;
        }
        h.begin(&[head]);
        let mut slices = 0;
        while h.mark_step(4) > 0 {
            slices += 1;
        }
        assert_eq!(slices, 5, "20 objects scanned 4 at a time");
    }
}
