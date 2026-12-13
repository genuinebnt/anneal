//! Dominators against the textbook set definition, on random graphs that include irreducible ones.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::cfg::{Cfg, dom_info};
use crate::checks::generate::Rng;

/// Textbook definition: Dom(entry) = {entry}; Dom(n) = {n} + intersection of Dom(p) over reachable preds.
fn naive_dom(succs: &[Vec<usize>], c: &Cfg) -> Vec<BTreeSet<usize>> {
    let n = succs.len();
    let all: BTreeSet<usize> = (0..n).filter(|&b| c.reachable(b)).collect();
    let mut dom: Vec<BTreeSet<usize>> = (0..n)
        .map(|b| if b == 0 { [0].into() } else { all.clone() })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for b in 1..n {
            if !c.reachable(b) {
                continue;
            }
            let mut it = c.preds[b].iter().filter(|&&p| c.reachable(p));
            let mut s = dom[*it.next().unwrap()].clone();
            for &p in it {
                s = s.intersection(&dom[p]).copied().collect();
            }
            s.insert(b);
            if s != dom[b] {
                dom[b] = s;
                changed = true;
            }
        }
    }
    dom
}

/// Cooper-Harvey-Kennedy dominators against the set definition on 800 random graphs.
#[allow(clippy::needless_range_loop)] // `b` indexes the graph and the oracle's sets together
pub fn verify_dominators() -> String {
    let mut out = String::new();
    let mut r = Rng::new(0xD0D0);
    let (mut graphs, mut irreducible) = (0, 0);
    for _ in 0..800 {
        let n = 2 + r.below(10) as usize;
        let succs: Vec<Vec<usize>> = (0..n)
            .map(|_| {
                (0..r.below(3))
                    .map(|_| r.below(n as u64) as usize)
                    .collect()
            })
            .collect();
        let c = dom_info(&succs);
        let nd = naive_dom(&succs, &c);
        for b in 0..n {
            if !c.reachable(b) {
                continue;
            }
            for a in 0..n {
                assert_eq!(
                    c.dominates(a, b),
                    nd[b].contains(&a),
                    "dominates({a},{b}) disagrees with the set definition"
                );
            }
        }
        // a back edge u->h must have h dominating u; a retreating edge whose target does NOT dominate means irreducible
        let retreating = (0..n).any(|u| {
            c.reachable(u)
                && succs[u]
                    .iter()
                    .any(|&s| c.num[s] <= c.num[u] && !c.dominates(s, u))
        });
        irreducible += retreating as usize;
        graphs += 1;
    }
    writeln!(out, "-- dominators: CHK == set-intersection definition on {graphs} random graphs ({irreducible} irreducible ones, loops there are not 'natural')").unwrap();
    out
}
