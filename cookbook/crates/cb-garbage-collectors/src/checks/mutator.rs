//! The seeded random mutator. [`drive`] allocates, links, unlinks, makes cycles, drops and copies roots and mutates
//! payloads, on the heap and the model in lock step, and runs the oracle after every collection.

use std::time::{Duration, Instant};

use crate::checks::oracle::{Model, check};
use crate::heap::{Heap, NF, NIL, Ref};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 11) % n as u64) as usize
    }
}

#[derive(Default, Debug)]
pub struct Report {
    /// Completed GC cycles.
    pub cycles: usize,
    /// Oracle checks that ran (and passed).
    pub checks: usize,
    /// Objects the mutator allocated.
    pub allocs: usize,
    /// The most objects alive at once.
    pub max_live: usize,
    /// Time spent inside the collector.
    pub gc_time: Duration,
    /// Time for the whole run, mutator included.
    pub total: Duration,
}

/// Pick an object by walking a random path from a random root, in lock step on heap and model.
fn pick(
    heap: &dyn Heap,
    roots: &[Ref],
    m: &Model,
    rng: &mut Rng,
) -> Result<Option<(Ref, usize)>, String> {
    let slot = rng.below(roots.len());
    let steps = rng.below(5);
    let (mut h, Some(mut mi)) = (roots[slot], m.roots[slot]) else {
        return if roots[slot] == NIL {
            Ok(None)
        } else {
            Err("root nil-ness differs".into())
        };
    };
    for _ in 0..steps {
        let i = rng.below(NF);
        let v = heap
            .view(h)
            .ok_or("DANGLING reference met by the mutator")?;
        match (v.fields[i], m.objs[mi].fields[i]) {
            (NIL, None) => break,
            (NIL, Some(_)) | (_, None) => return Err("field nil-ness differs".into()),
            (hf, Some(mf)) => (h, mi) = (hf, mf),
        }
    }
    let v = heap
        .view(h)
        .ok_or("DANGLING reference met by the mutator")?;
    if v.payload != m.objs[mi].payload {
        return Err("object contents corrupted".into());
    }
    Ok(Some((h, mi)))
}

pub fn drive(
    heap: &mut dyn Heap,
    seed: u64,
    ops: usize,
    nroots: usize,
    verify: bool,
) -> Result<Report, String> {
    let mut rng = Rng(seed);
    let mut m = Model::new(nroots);
    let mut roots = vec![NIL; nroots];
    let mut rep = Report::default();
    let start = Instant::now();
    let mut counter = 0u64;
    for step in 0..ops {
        match rng.below(100) {
            0..=29 => {
                counter += 1;
                let tag = rng.below(4) as u8;
                let slot = rng.below(nroots);
                let r = heap.alloc(tag, counter);
                let id = m.alloc(tag, counter);
                heap.set_root(&mut roots, slot, r);
                m.roots[slot] = Some(id);
                rep.allocs += 1;
            }
            30..=64 => {
                if let (Some(a), Some(b)) = (
                    pick(heap, &roots, &m, &mut rng)?,
                    pick(heap, &roots, &m, &mut rng)?,
                ) {
                    let i = rng.below(NF);
                    heap.set_field(a.0, i, b.0);
                    m.objs[a.1].fields[i] = Some(b.1);
                }
            }
            65..=74 => {
                if let Some(a) = pick(heap, &roots, &m, &mut rng)? {
                    let i = rng.below(NF);
                    heap.set_field(a.0, i, NIL);
                    m.objs[a.1].fields[i] = None;
                }
            }
            75..=82 => {
                let slot = rng.below(nroots);
                heap.set_root(&mut roots, slot, NIL);
                m.roots[slot] = None;
            }
            83..=90 => {
                if let Some(a) = pick(heap, &roots, &m, &mut rng)? {
                    let slot = rng.below(nroots);
                    heap.set_root(&mut roots, slot, a.0);
                    m.roots[slot] = Some(a.1);
                }
            }
            91..=94 => {
                if let Some(a) = pick(heap, &roots, &m, &mut rng)? {
                    counter += 1;
                    heap.set_payload(a.0, counter);
                    m.objs[a.1].payload = counter;
                }
            }
            _ => {
                // Build a 2-cycle (or a self-loop) on purpose: the case RC cannot reclaim.
                if let (Some(a), Some(b)) = (
                    pick(heap, &roots, &m, &mut rng)?,
                    pick(heap, &roots, &m, &mut rng)?,
                ) {
                    heap.set_field(a.0, 0, b.0);
                    m.objs[a.1].fields[0] = Some(b.1);
                    heap.set_field(b.0, 1, a.0);
                    m.objs[b.1].fields[1] = Some(a.1);
                }
            }
        }
        let t = Instant::now();
        let done = heap.tick(&mut roots);
        rep.gc_time += t.elapsed();
        rep.max_live = rep.max_live.max(heap.live_objects());
        if done {
            rep.cycles += 1;
            if verify {
                check(heap, &roots, &mut m, heap.exact_after_tick())?;
                rep.checks += 1;
                if !heap.exact_after_tick() && rep.cycles % 3 == 0 {
                    heap.collect(&mut roots); // a full collection settles floating garbage
                    check(heap, &roots, &mut m, true)?;
                    rep.checks += 1;
                }
            }
        } else if verify && heap.leaks_cycles() && step % 500 == 0 {
            check(heap, &roots, &mut m, false)?;
            rep.checks += 1;
        }
    }
    if verify {
        let t = Instant::now();
        heap.settle(&mut roots);
        if !heap.leaks_cycles() {
            heap.collect(&mut roots);
        }
        rep.gc_time += t.elapsed();
        check(heap, &roots, &mut m, true)?;
        rep.checks += 1;
    }
    rep.total = start.elapsed();
    Ok(rep)
}
