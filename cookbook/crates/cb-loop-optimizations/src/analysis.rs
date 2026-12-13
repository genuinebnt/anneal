//! What the passes share: liveness (a backward dataflow), the definitions inside a loop, the registers that hold
//! constants, a preheader for a loop (made when missing), and a driver that runs a pass on every loop, recomputing
//! the CFG after each change.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::cfg::{Cfg, Loop, dom_info, find_loops};
use crate::ir::{Block, Func, Ins, Reg, Term};

pub(crate) fn liveness(f: &Func) -> (Vec<BTreeSet<Reg>>, Vec<BTreeSet<Reg>>) {
    let n = f.blocks.len();
    let (mut lin, mut lout) = (vec![BTreeSet::new(); n], vec![BTreeSet::new(); n]);
    let mut changed = true;
    while changed {
        changed = false;
        for b in (0..n).rev() {
            let mut out = BTreeSet::new();
            for s in f.blocks[b].term.succs() {
                out.extend(lin[s].iter().copied());
            }
            let mut live = out.clone();
            live.extend(f.blocks[b].term.uses());
            for ins in f.blocks[b].ins.iter().rev() {
                if let Some(d) = ins.def() {
                    live.remove(&d);
                }
                live.extend(ins.uses());
            }
            if live != lin[b] || out != lout[b] {
                lin[b] = live;
                lout[b] = out;
                changed = true;
            }
        }
    }
    (lin, lout)
}
pub(crate) fn loop_defs(f: &Func, body: &BTreeSet<usize>) -> HashMap<Reg, usize> {
    let mut m = HashMap::new();
    for &b in body {
        for ins in &f.blocks[b].ins {
            if let Some(d) = ins.def() {
                *m.entry(d).or_insert(0) += 1;
            }
        }
    }
    m
}
/// Registers with exactly one definition in the whole function and that definition is a constant.
pub(crate) fn const_regs(f: &Func) -> HashMap<Reg, i64> {
    let (mut cnt, mut val) = (HashMap::<Reg, usize>::new(), HashMap::new());
    for b in &f.blocks {
        for ins in &b.ins {
            if let Some(d) = ins.def() {
                *cnt.entry(d).or_insert(0) += 1;
                if let Ins::Const(_, c) = ins {
                    val.insert(d, *c);
                }
            }
        }
    }
    val.retain(|r, _| cnt[r] == 1);
    val
}
/// Returns a block that runs exactly once per loop entry and falls into the header (creating one if needed).
pub(crate) fn ensure_preheader(f: &mut Func, c: &Cfg, lp: &Loop) -> Option<usize> {
    let h = lp.header;
    let outside: Vec<usize> = c.preds[h]
        .iter()
        .copied()
        .filter(|p| !lp.body.contains(p) && c.reachable(*p))
        .collect();
    if h == 0 || outside.is_empty() {
        return None;
    }
    if outside.len() == 1 && f.blocks[outside[0]].term == Term::Jmp(h) {
        return Some(outside[0]);
    }
    let nb = f.blocks.len();
    f.blocks.push(Block {
        ins: vec![],
        term: Term::Jmp(h),
    });
    for p in outside {
        f.blocks[p].term.retarget(h, nb);
    }
    Some(nb)
}
/// Loop driver: run `step` on each loop (inner first) once, recomputing the CFG after every change.
pub(crate) fn for_each_loop(
    f: &mut Func,
    mut step: impl FnMut(&mut Func, &Cfg, &Loop) -> usize,
) -> usize {
    let (mut total, mut done) = (0, HashSet::new());
    loop {
        let cfg = dom_info(&f.succ_lists());
        let loops = find_loops(f, &cfg);
        let Some(lp) = loops.iter().find(|l| !done.contains(&l.header)) else {
            return total;
        };
        done.insert(lp.header);
        total += step(f, &cfg, lp);
    }
}
