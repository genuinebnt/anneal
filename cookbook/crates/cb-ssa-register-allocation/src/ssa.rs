//! SSA construction: place phis at the iterated dominance frontier of every variable's definitions, then rename down
//! the dominator tree so each variable has exactly one definition. `check_ssa` asserts the property that makes SSA
//! sound: every use is dominated by its definition.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::dom::{DomInfo, compute_dom};
use crate::ir::{Func, Inst, Opnd, Phi, Var, var_of};

fn fresh_version(f: &mut Func, o: Var, counter: &mut [usize]) -> Var {
    counter[o] += 1;
    let name = format!("{}.{}", f.names[o], counter[o]);
    f.new_var(name, Some(o))
}

fn rename(
    f: &mut Func,
    b: usize,
    dom: &DomInfo,
    stacks: &mut Vec<Vec<Var>>,
    counter: &mut Vec<usize>,
) {
    let mut pushed: Vec<Var> = vec![];
    for i in 0..f.blocks[b].phis.len() {
        let o = f.orig[f.blocks[b].phis[i].dst];
        let nv = fresh_version(f, o, counter);
        f.blocks[b].phis[i].dst = nv;
        stacks[o].push(nv);
        pushed.push(o);
    }
    if b == 0 {
        for i in 0..f.params.len() {
            let o = f.params[i];
            let nv = fresh_version(f, o, counter);
            f.params[i] = nv;
            stacks[o].push(nv);
            pushed.push(o);
        }
    }
    // An unwritten variable reads as 0: the interpreter zero-initialises, and such phi inputs are dead anyway.
    let top = |stacks: &Vec<Vec<Var>>, v: Var| {
        stacks[v]
            .last()
            .map(|&n| Opnd::Var(n))
            .unwrap_or(Opnd::Const(0))
    };
    let mut insts = std::mem::take(&mut f.blocks[b].insts);
    for inst in insts.iter_mut() {
        for op in inst.operands_mut() {
            if let Opnd::Var(x) = *op {
                *op = top(stacks, x);
            }
        }
        if let Inst::Def(d, _) = inst {
            let o = *d;
            let nv = fresh_version(f, o, counter);
            *d = nv;
            stacks[o].push(nv);
            pushed.push(o);
        }
    }
    f.blocks[b].insts = insts;
    for op in f.blocks[b].term.operands_mut() {
        if let Opnd::Var(x) = *op {
            *op = top(stacks, x);
        }
    }
    let mut succs = f.blocks[b].term.succs();
    succs.dedup();
    for s in succs {
        for ph in f.blocks[s].phis.iter_mut() {
            let o = f.orig[ph.dst];
            ph.args.push((b, top(stacks, o)));
        }
    }
    for &ch in &dom.children[b] {
        rename(f, ch, dom, stacks, counter);
    }
    for o in pushed {
        stacks[o].pop();
    }
}

/// Returns the number of phis inserted. Minimal SSA: a phi for every iterated-frontier block, dead ones removed later.
pub(crate) fn to_ssa(f: &mut Func, dom: &DomInfo) -> usize {
    let n_orig = f.names.len();
    let mut defsites: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_orig];
    for &p in &f.params {
        defsites[p].insert(0);
    }
    for (b, blk) in f.blocks.iter().enumerate() {
        for i in &blk.insts {
            if let Some(d) = i.def() {
                defsites[d].insert(b);
            }
        }
    }
    let mut count = 0;
    let mut placed: HashSet<(usize, Var)> = HashSet::new();
    for (x, sites) in defsites.iter().enumerate().take(n_orig) {
        let mut work: Vec<usize> = sites.iter().copied().collect();
        while let Some(b) = work.pop() {
            for &d in &dom.frontier[b] {
                if placed.insert((d, x)) {
                    f.blocks[d].phis.push(Phi {
                        dst: x,
                        args: vec![],
                    });
                    count += 1;
                    if !sites.contains(&d) {
                        work.push(d); // a phi is itself a definition: iterate the frontier
                    }
                }
            }
        }
    }
    let mut stacks = vec![vec![]; n_orig];
    let mut counter = vec![0; n_orig];
    rename(f, 0, dom, &mut stacks, &mut counter);
    count
}

/// Asserts single assignment, phi shape, and that every use is dominated by its definition. Returns the number of defs.
pub(crate) fn check_ssa(f: &Func) -> usize {
    let dom = compute_dom(f);
    let preds = f.preds();
    let mut site: HashMap<Var, (usize, i64)> = HashMap::new();
    let mut define = |v: Var, b: usize, pos: i64| {
        assert!(
            site.insert(v, (b, pos)).is_none(),
            "{} defined twice: not SSA",
            f.names[v]
        );
    };
    for &p in &f.params {
        define(p, 0, -1);
    }
    for (b, blk) in f.blocks.iter().enumerate() {
        for ph in &blk.phis {
            define(ph.dst, b, -1);
        }
        for (i, inst) in blk.insts.iter().enumerate() {
            if let Some(d) = inst.def() {
                define(d, b, i as i64);
            }
        }
    }
    for (b, blk) in f.blocks.iter().enumerate() {
        let ok = |x: Var, pos: i64| {
            let (db, dp) = *site
                .get(&x)
                .unwrap_or_else(|| panic!("use of undefined {}", f.names[x]));
            if db == b {
                dp < pos
            } else {
                dom.dominates(db, b)
            }
        };
        for ph in &blk.phis {
            let keys: BTreeSet<usize> = ph.args.iter().map(|a| a.0).collect();
            assert_eq!(
                keys,
                preds[b].iter().copied().collect(),
                "phi args must match predecessors of b{b}"
            );
            for &(p, o) in &ph.args {
                if let Some(x) = var_of(o) {
                    let (db, _) = site[&x];
                    assert!(
                        dom.dominates(db, p),
                        "phi arg {} not dominated at end of b{p}",
                        f.names[x]
                    );
                }
            }
        }
        for (i, inst) in blk.insts.iter().enumerate() {
            for u in inst.uses() {
                assert!(
                    ok(u, i as i64),
                    "use of {} in b{b} not dominated by its def",
                    f.names[u]
                );
            }
        }
        for u in blk.term.uses() {
            assert!(
                ok(u, blk.insts.len() as i64),
                "terminator use of {} not dominated",
                f.names[u]
            );
        }
    }
    site.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interp::interp;
    use crate::source::tests::sum_to;
    use crate::source::{eval_prog, lower_prog};

    #[test]
    fn a_loop_gets_phis_and_still_computes_the_same() {
        let mut f = lower_prog(&sum_to());
        let d = compute_dom(&f);
        let phis = to_ssa(&mut f, &d);
        assert!(phis >= 2, "s and i both meet at the loop header");
        check_ssa(&f); // one definition per variable, every use dominated by it
        for n in -1..8 {
            assert_eq!(interp(&f, &[n]), eval_prog(&sum_to(), &[n]));
        }
    }
}
