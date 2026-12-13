//! The oracle: a plain model graph that never frees anything. After a collection, [`check`] walks the heap and the
//! model in lock step from the roots. They must be isomorphic (same tags, payloads, sharing and cycles, even when
//! objects moved), the live count must match the reachable count when the collection is exact, and the heap's own
//! invariants must hold.

use std::collections::{HashMap, VecDeque};

use crate::heap::{Heap, NF, NIL, Ref};

pub(crate) struct MObj {
    tag: u8,
    pub(crate) payload: u64,
    pub(crate) fields: [Option<usize>; NF],
}

pub(crate) struct Model {
    pub(crate) objs: Vec<MObj>,
    pub(crate) roots: Vec<Option<usize>>,
    gone: Vec<bool>, // garbage that some exact collection has already reclaimed
}

impl Model {
    pub(crate) fn new(nroots: usize) -> Model {
        Model {
            objs: Vec::new(),
            roots: vec![None; nroots],
            gone: Vec::new(),
        }
    }
    pub(crate) fn alloc(&mut self, tag: u8, payload: u64) -> usize {
        self.objs.push(MObj {
            tag,
            payload,
            fields: [None; NF],
        });
        self.gone.push(false);
        self.objs.len() - 1
    }
    fn reachable(&self) -> Vec<bool> {
        let mut seen = vec![false; self.objs.len()];
        let mut stack: Vec<usize> = self.roots.iter().flatten().copied().collect();
        while let Some(x) = stack.pop() {
            if !std::mem::replace(&mut seen[x], true) {
                stack.extend(self.objs[x].fields.iter().flatten());
            }
        }
        seen
    }
    /// What pure reference counting cannot free: garbage reachable from a garbage cycle. Peel garbage objects
    /// with no garbage referrers (what RC's cascade does); whatever cannot be peeled leaks.
    fn leaked_by_rc(&self, reach: &[bool]) -> usize {
        let in_g = |i: usize| !reach[i] && !self.gone[i];
        let mut indeg = vec![0usize; self.objs.len()];
        for i in (0..self.objs.len()).filter(|&i| in_g(i)) {
            for &t in self.objs[i].fields.iter().flatten().filter(|&&t| in_g(t)) {
                indeg[t] += 1;
            }
        }
        let mut queue: Vec<usize> = (0..self.objs.len())
            .filter(|&i| in_g(i) && indeg[i] == 0)
            .collect();
        let (mut peeled, total) = (0, (0..self.objs.len()).filter(|&i| in_g(i)).count());
        while let Some(x) = queue.pop() {
            peeled += 1;
            for &t in self.objs[x].fields.iter().flatten().filter(|&&t| in_g(t)) {
                indeg[t] -= 1;
                if indeg[t] == 0 {
                    queue.push(t);
                }
            }
        }
        total - peeled
    }
}

/// Walk heap and model in lock step from the roots; they must be isomorphic (same tags, payloads, shape,
/// sharing). Returns the number of reachable objects. A dangling handle is an error, not a panic.
pub(crate) fn check_graph(heap: &dyn Heap, roots: &[Ref], m: &Model) -> Result<usize, String> {
    let mut h2m: HashMap<Ref, usize> = HashMap::new();
    let mut m2h: HashMap<usize, Ref> = HashMap::new();
    let mut queue = VecDeque::new();
    for (s, &r) in roots.iter().enumerate() {
        match (r, m.roots[s]) {
            (NIL, None) => {}
            (NIL, Some(_)) | (_, None) => return Err(format!("root {s}: nil-ness differs")),
            (h, Some(mi)) => queue.push_back((h, mi)),
        }
    }
    while let Some((h, mi)) = queue.pop_front() {
        match (h2m.get(&h), m2h.get(&mi)) {
            (Some(&x), Some(&y)) if x == mi && y == h => continue,
            (None, None) => {}
            _ => return Err("sharing/cycle structure differs".into()),
        }
        h2m.insert(h, mi);
        m2h.insert(mi, h);
        let v = heap
            .view(h)
            .ok_or_else(|| format!("DANGLING reference {h:#x} (reachable object lost)"))?;
        let mo = &m.objs[mi];
        if v.tag != mo.tag || v.payload != mo.payload {
            return Err(format!(
                "contents differ at {h:#x}: heap payload {} vs model {}",
                v.payload, mo.payload
            ));
        }
        for i in 0..NF {
            match (v.fields[i], mo.fields[i]) {
                (NIL, None) => {}
                (NIL, Some(_)) | (_, None) => return Err("field nil-ness differs".into()),
                (hf, Some(mf)) => queue.push_back((hf, mf)),
            }
        }
    }
    Ok(h2m.len())
}

pub(crate) fn check(
    heap: &dyn Heap,
    roots: &[Ref],
    m: &mut Model,
    exact: bool,
) -> Result<usize, String> {
    let reachable = check_graph(heap, roots, m)?;
    heap.check_invariants(roots)?;
    let live = heap.live_objects();
    let reach = m.reachable();
    if heap.leaks_cycles() {
        let leaked = m.leaked_by_rc(&reach);
        if live != reachable + leaked {
            return Err(format!(
                "RC: live {live} != reachable {reachable} + cyclic garbage {leaked}"
            ));
        }
    } else if exact {
        if live != reachable {
            return Err(format!(
                "garbage not reclaimed: live {live} vs reachable {reachable}"
            ));
        }
        for (g, &r) in m.gone.iter_mut().zip(&reach) {
            *g |= !r;
        }
    } else if live < reachable {
        return Err("fewer live objects than reachable ones".into());
    }
    Ok(reachable)
}
