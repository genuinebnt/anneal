//! Loop structure. Dominators by Cooper, Harvey and Kennedy's iterative algorithm over reverse postorder; a BACK
//! EDGE is an edge u -> h where h dominates u; the NATURAL LOOP of h is h plus every block that reaches u without
//! passing h. Loops come out inner first.

use std::collections::{BTreeMap, BTreeSet};

use crate::ir::Func;

pub(crate) struct Cfg {
    pub(crate) preds: Vec<Vec<usize>>,
    pub(crate) rpo: Vec<usize>,
    pub(crate) num: Vec<usize>, // rpo number, MAX if unreachable
    idom: Vec<usize>,
}
pub(crate) fn dom_info(succs: &[Vec<usize>]) -> Cfg {
    let n = succs.len();
    let mut preds = vec![vec![]; n];
    for (b, ss) in succs.iter().enumerate() {
        for &s in ss {
            preds[s].push(b);
        }
    }
    // iterative DFS postorder
    let (mut seen, mut post) = (vec![false; n], vec![]);
    let mut stack = vec![(0usize, 0usize)];
    seen[0] = true;
    while let Some(&(v, i)) = stack.last() {
        if i < succs[v].len() {
            stack.last_mut().unwrap().1 += 1;
            let w = succs[v][i];
            if !seen[w] {
                seen[w] = true;
                stack.push((w, 0));
            }
        } else {
            post.push(v);
            stack.pop();
        }
    }
    let rpo: Vec<usize> = post.into_iter().rev().collect();
    let mut num = vec![usize::MAX; n];
    for (i, &b) in rpo.iter().enumerate() {
        num[b] = i;
    }
    let mut idom = vec![usize::MAX; n];
    idom[0] = 0;
    let mut changed = true;
    while changed {
        changed = false;
        for &b in rpo.iter().skip(1) {
            let mut new = usize::MAX;
            for &p in &preds[b] {
                if idom[p] == usize::MAX {
                    continue;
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
    Cfg {
        preds,
        rpo,
        num,
        idom,
    }
}
/// The two-finger walk up the dominator tree: the finger with the larger rpo number is deeper, so move it up.
fn intersect(idom: &[usize], num: &[usize], mut a: usize, mut b: usize) -> usize {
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
impl Cfg {
    pub(crate) fn dominates(&self, a: usize, mut b: usize) -> bool {
        if self.idom[b] == usize::MAX {
            return false;
        }
        loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = self.idom[b];
        }
    }
    pub(crate) fn reachable(&self, b: usize) -> bool {
        self.num[b] != usize::MAX
    }
}

pub(crate) struct Loop {
    pub(crate) header: usize,
    pub(crate) body: BTreeSet<usize>,
    pub(crate) latches: Vec<usize>,
}
pub(crate) fn find_loops(f: &Func, c: &Cfg) -> Vec<Loop> {
    let mut by_header: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (t, b) in f.blocks.iter().enumerate() {
        if !c.reachable(t) {
            continue;
        }
        for s in b.term.succs() {
            if c.dominates(s, t) {
                by_header.entry(s).or_default().push(t);
            }
        }
    }
    let mut loops = vec![];
    for (h, latches) in by_header {
        let mut body: BTreeSet<usize> = [h].into();
        let mut work = latches.clone();
        while let Some(x) = work.pop() {
            if body.insert(x) {
                work.extend(c.preds[x].iter().copied());
            }
        }
        loops.push(Loop {
            header: h,
            body,
            latches,
        });
    }
    loops.sort_by_key(|l| l.body.len()); // inner loops first
    loops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_a_diamond_only_the_entry_and_the_join_dominate_the_join() {
        // 0 -> 1, 0 -> 2, 1 -> 3, 2 -> 3
        let c = dom_info(&[vec![1, 2], vec![3], vec![3], vec![]]);
        assert!(c.dominates(0, 3) && c.dominates(3, 3));
        assert!(!c.dominates(1, 3) && !c.dominates(2, 3));
    }

    #[test]
    fn an_unreachable_block_is_dominated_by_nothing() {
        let c = dom_info(&[vec![], vec![0]]);
        assert!(!c.reachable(1));
        assert!(!c.dominates(0, 1));
    }
}
