//! The correctness checks: all six exact algorithms agree on 2,000 random queries (and with brute force when n <= 6),
//! DPccp's pair counts match the closed forms, DPhyp is exact on random hypergraphs, and no heuristic beats
//! the optimum.

use crate::bottom_up::{dp_ccp, dp_hyp, dp_size, dp_sub};
use crate::graph::gen_hyper;
use crate::heuristics::{
    adaptive, goo, greedy_order, idp, left_deep_cost, linearized, linearized_dp,
};
use crate::query::{SHAPES, Shape, gen_query};
use crate::top_down::{brute, top_down};
use crate::util::{Rng, same};

pub fn check_equivalence() -> [[u64; 6]; 5] {
    let mut rng = Rng::new(0x751);
    let mut totals = [[0u64; 6]; 5]; // per shape: queries, dpsize checks, dpsub checks, pairs, td naive checks, td branch checks
    for q_no in 0..2000 {
        let shape = SHAPES[q_no % 5];
        let n = 2 + rng.below(9) as usize; // 2..=10
        let q = gen_query(&mut rng, shape, n);
        let g = q.to_graph();
        let (size, sub, ccp, hyp) = (dp_size(&g), dp_sub(&g), dp_ccp(&g), dp_hyp(&g));
        let (tn, tb) = (top_down(&g, false), top_down(&g, true));
        let opt = ccp.best(&g);
        assert!(
            opt.is_finite(),
            "{shape:?} n={n}: connected query must have a plan"
        );
        for (name, c) in [
            ("DPsize", size.best(&g)),
            ("DPsub", sub.best(&g)),
            ("DPhyp", hyp.best(&g)),
            ("TD naive", tn.0),
            ("TD branch", tb.0),
        ] {
            assert!(
                same(c, opt),
                "{name} disagrees on {shape:?} n={n}: {c} vs {opt}"
            );
        }
        if n <= 6 {
            assert!(
                same(brute(&g, g.full()).unwrap(), opt),
                "brute force disagrees"
            );
        }
        // every csg-cmp pair is visited exactly once by DPccp, DPhyp, DPsub, DPsize/2 and both partitioners
        let p = ccp.pairs;
        assert_eq!(ccp.checks, p, "DPccp must not waste candidates");
        assert!(
            sub.pairs == p && size.pairs == p && hyp.pairs == p && tn.1 == p && tb.1 == p,
            "pair counts differ {shape:?} n={n}"
        );
        assert!(
            tb.2 <= tn.2,
            "branching must not test more splits than generate-and-test"
        );
        let t = &mut totals[q_no % 5];
        t[0] += 1;
        t[1] += size.checks;
        t[2] += sub.checks;
        t[3] += p;
        t[4] += tn.2;
        t[5] += tb.2;
    }
    for t in &totals {
        assert!(t[1] >= t[3] && t[2] >= t[3]);
    }
    // DPsize/DPsub must test strictly more than DPccp on the sparse shapes
    assert!(totals[0][1] > 2 * totals[0][3] && totals[2][2] > totals[2][3]);
    totals
}

pub fn closed_form_chain(n: u64) -> u64 {
    (n * n * n - n) / 6
}
pub fn closed_form_star(n: u64) -> u64 {
    (n - 1) * (1 << (n - 2))
}
#[allow(clippy::manual_div_ceil)] // the closed form as the paper writes it, not div_ceil
pub fn closed_form_clique(n: u64) -> u64 {
    (3u64.pow(n as u32) - (1 << (n + 1)) + 1) / 2
}

pub fn check_closed_forms(rng: &mut Rng) {
    for n in 2..=12usize {
        for (shape, f) in [
            (Shape::Chain, closed_form_chain as fn(u64) -> u64),
            (Shape::Star, closed_form_star),
            (Shape::Clique, closed_form_clique),
        ] {
            let g = gen_query(rng, shape, n).to_graph();
            let dp = dp_ccp(&g);
            assert_eq!(dp.pairs, f(n as u64), "{shape:?} n={n}");
        }
    }
}

pub fn check_hypergraphs() -> (usize, usize) {
    let mut rng = Rng::new(0xD9);
    let (mut planned, mut impossible) = (0, 0);
    for i in 0..600 {
        let n = 3 + i % 6; // 3..=8
        let g = gen_hyper(&mut rng, n);
        let (hyp, sub) = (dp_hyp(&g), dp_sub(&g));
        let oracle = brute(&g, g.full());
        match oracle {
            Some(c) => {
                planned += 1;
                assert!(
                    same(hyp.best(&g), c) && same(sub.best(&g), c),
                    "DPhyp != brute force on n={n}: {} vs {c}",
                    hyp.best(&g)
                );
                assert_eq!(
                    hyp.pairs, sub.pairs,
                    "DPhyp must enumerate exactly the valid pairs"
                );
            }
            None => {
                impossible += 1;
                assert!(!hyp.best(&g).is_finite(), "DPhyp invented a plan");
            }
        }
    }
    assert!(planned >= 300);
    (planned, impossible)
}

pub fn check_heuristics(rng: &mut Rng) {
    for i in 0..300 {
        let n = 5 + i % 8; // 5..=12
        let q = gen_query(rng, SHAPES[i % 5], n);
        let g = q.to_graph();
        let opt = dp_ccp(&g).best(&g);
        let (gc, lc, ic, (ac, _)) = (goo(&q), linearized(&q), idp(&q, 3), adaptive(&q));
        for (name, c) in [("GOO", gc), ("linearised", lc), ("IDP-3", ic)] {
            assert!(
                c >= opt * (1.0 - 1e-9),
                "{name} beat the optimum: {c} < {opt}"
            );
        }
        assert!(same(ac, opt), "adaptive uses exact DP at n<=12");
        if n <= 9 {
            assert!(same(idp(&q, n), opt), "IDP with k=n is exact DP");
        }
        let order = greedy_order(&q);
        assert!(
            linearized_dp(&q, &order) <= left_deep_cost(&q, &order) * (1.0 + 1e-9),
            "interval DP includes the left-deep tree"
        );
    }
}
