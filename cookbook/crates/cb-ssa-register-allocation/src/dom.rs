//! The control-flow graph's structure: reverse postorder, dominators with the Cooper-Harvey-Kennedy algorithm,
//! dominance frontiers, and loop depths from back edges.
//!
//! CHK iterates over reverse postorder with a two-finger `intersect`. It is shorter than Lengauer-Tarjan and as fast in
//! practice on real CFGs. We cross-check it against the textbook definition: the set intersection of the dominators of
//! all predecessors.

use std::collections::{BTreeMap, BTreeSet};

use crate::ir::Func;

pub(crate) fn rpo_order(f: &Func) -> Vec<usize> {
    let mut seen = vec![false; f.blocks.len()];
    let mut post = vec![];
    let mut stack = vec![(0usize, 0usize)];
    seen[0] = true;
    while let Some(&(b, i)) = stack.last() {
        let succs = f.blocks[b].term.succs();
        if i < succs.len() {
            stack.last_mut().unwrap().1 += 1;
            let s = succs[i];
            if !seen[s] {
                seen[s] = true;
                stack.push((s, 0));
            }
        } else {
            post.push(b);
            stack.pop();
        }
    }
    post.reverse();
    post
}

pub(crate) struct DomInfo {
    pub(crate) idom: Vec<usize>, // usize::MAX = unreachable; idom[0] = 0
    pub(crate) children: Vec<Vec<usize>>,
    pub(crate) frontier: Vec<BTreeSet<usize>>,
    pub(crate) rounds: usize,
}

impl DomInfo {
    fn reachable(&self, b: usize) -> bool {
        self.idom[b] != usize::MAX
    }
    pub(crate) fn dominates(&self, a: usize, mut b: usize) -> bool {
        loop {
            if a == b {
                return true;
            }
            if b == 0 || self.idom[b] == usize::MAX {
                return false;
            }
            b = self.idom[b];
        }
    }
}

/// Cooper-Harvey-Kennedy: iterate idom[b] = intersect(processed preds) in reverse postorder until nothing changes.
pub(crate) fn compute_dom(f: &Func) -> DomInfo {
    let n = f.blocks.len();
    let rpo = rpo_order(f);
    let mut num = vec![usize::MAX; n];
    for (i, &b) in rpo.iter().enumerate() {
        num[b] = i;
    }
    let preds = f.preds();
    let mut idom = vec![usize::MAX; n];
    idom[0] = 0;
    let (mut changed, mut rounds) = (true, 0);
    while changed {
        changed = false;
        rounds += 1;
        for &b in rpo.iter().skip(1) {
            let mut new = usize::MAX;
            for &p in &preds[b] {
                if idom[p] == usize::MAX {
                    continue; // not processed yet (or unreachable)
                }
                new = if new == usize::MAX {
                    p
                } else {
                    intersect(&idom, &num, p, new)
                };
            }
            if idom[b] != new {
                idom[b] = new;
                changed = true;
            }
        }
    }
    let mut children = vec![vec![]; n];
    for &b in rpo.iter().skip(1) {
        children[idom[b]].push(b);
    }
    // Frontier: walk up from each predecessor of a join until we reach the join's idom.
    let mut frontier = vec![BTreeSet::new(); n];
    for &b in &rpo {
        let ps: Vec<usize> = preds[b]
            .iter()
            .copied()
            .filter(|&p| idom[p] != usize::MAX)
            .collect();
        if ps.len() >= 2 {
            for p in ps {
                let mut runner = p;
                while runner != idom[b] {
                    frontier[runner].insert(b);
                    runner = idom[runner];
                }
            }
        }
    }
    DomInfo {
        idom,
        children,
        frontier,
        rounds,
    }
}

/// Two fingers walk up the (partial) dominator tree; entry has the smallest RPO number so deeper nodes have larger ones.
pub(crate) fn intersect(idom: &[usize], num: &[usize], mut a: usize, mut b: usize) -> usize {
    while a != b {
        while num[a] > num[b] {
            a = idom[a];
        }
        while num[b] > num[a] {
            b = idom[b];
        }
    }
    a
}

/// Textbook oracle: Dom(b) = {b} union intersection of Dom(p) over predecessors, from the "everything" start state.
fn naive_dom_sets(f: &Func) -> Vec<BTreeSet<usize>> {
    let n = f.blocks.len();
    let all: BTreeSet<usize> = (0..n).collect();
    let mut dom = vec![all; n];
    dom[0] = BTreeSet::from([0]);
    let preds = f.preds();
    let mut changed = true;
    while changed {
        changed = false;
        for b in 1..n {
            let mut it = preds[b].iter().map(|&p| dom[p].clone());
            let mut new = it.next().unwrap_or_default();
            for s in it {
                new = new.intersection(&s).copied().collect();
            }
            new.insert(b);
            if new != dom[b] {
                dom[b] = new;
                changed = true;
            }
        }
    }
    dom
}

pub(crate) fn check_dominators(f: &Func, d: &DomInfo) {
    let sets = naive_dom_sets(f);
    let preds = f.preds();
    for (b, set) in sets.iter().enumerate() {
        assert!(d.reachable(b), "generated CFGs are fully reachable");
        let chain: BTreeSet<usize> = (0..f.blocks.len()).filter(|&a| d.dominates(a, b)).collect();
        assert_eq!(chain, *set, "dominator set of b{b}");
    }
    // DF(x) = { y : x dominates a predecessor of y, but does not strictly dominate y }
    for x in 0..f.blocks.len() {
        let want: BTreeSet<usize> = (0..f.blocks.len())
            .filter(|&y| {
                preds[y].iter().any(|&p| d.dominates(x, p)) && !(x != y && d.dominates(x, y))
            })
            .collect();
        assert_eq!(d.frontier[x], want, "dominance frontier of b{x}");
    }
}

/// Natural-loop nesting depth per block, from back edges t->h where h dominates t.
pub(crate) fn loop_depths(f: &Func, d: &DomInfo) -> Vec<u32> {
    let preds = f.preds();
    let mut bodies: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (t, blk) in f.blocks.iter().enumerate() {
        for h in blk.term.succs() {
            if d.dominates(h, t) {
                let body = bodies.entry(h).or_default();
                body.insert(h);
                let mut work = vec![t];
                while let Some(x) = work.pop() {
                    if body.insert(x) {
                        work.extend(preds[x].iter().copied());
                    }
                }
            }
        }
    }
    let mut depth = vec![0; f.blocks.len()];
    for body in bodies.values() {
        for &b in body {
            depth[b] += 1;
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::lower_prog;
    use crate::source::tests::sum_to;

    #[test]
    fn chk_agrees_with_the_set_definition_and_finds_the_loop() {
        let f = lower_prog(&sum_to());
        let d = compute_dom(&f);
        check_dominators(&f, &d); // panics if CHK and the naive sets disagree
        assert_eq!(d.idom[0], 0, "the entry is its own immediate dominator");
        assert!(
            d.rounds <= 3,
            "CHK converges in a few rounds on a structured CFG"
        );
        assert_eq!(
            *loop_depths(&f, &d).iter().max().unwrap(),
            1,
            "one loop, one deep"
        );
    }
}
