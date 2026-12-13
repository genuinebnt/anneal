//! The demos and the tables: an optimal plan, a hypergraph plan, search effort by shape, plan quality of the
//! heuristics, and the large queries with their timings (printed, never asserted).

use std::time::Instant;

use crate::bottom_up::{dp_ccp, dp_hyp, dp_size, dp_sub};
use crate::graph::{Graph, HEdge, explain};
use crate::heuristics::{adaptive, goo, idp, linearized};
use crate::query::{Query, SHAPES, Shape, gen_query};
use crate::top_down::{brute, top_down};
use crate::util::{INF, Rng, same};

pub fn demo_plan() {
    let mut rng = Rng::new(7);
    let q = gen_query(&mut rng, Shape::Random, 5);
    let g = q.to_graph();
    let dp = dp_ccp(&g);
    let mut s = String::new();
    explain(&g, &dp, g.full(), 1, &mut s);
    println!(
        "optimal plan for a 5-relation random query (C_out cost {:.1}):\n{s}",
        dp.best(&g)
    );
}

pub fn demo_hyper() {
    // R0 -- R1 (simple), ({R0,R1}) -- R2 (complex predicate / outer-join barrier), R2 -- R3 (simple)
    let card = vec![1000.0, 200.0, 50.0, 4000.0];
    let edges = vec![
        HEdge {
            u: 0b0001,
            v: 0b0010,
            sel: 0.01,
        },
        HEdge {
            u: 0b0011,
            v: 0b0100,
            sel: 0.02,
        },
        HEdge {
            u: 0b0100,
            v: 0b1000,
            sel: 0.001,
        },
    ];
    let g = Graph::new(card, edges);
    let dp = dp_hyp(&g);
    let mut s = String::new();
    explain(&g, &dp, g.full(), 1, &mut s);
    println!(
        "DPhyp on a hypergraph ({{R0,R1}}-R2 must stay together; R2 cannot join R0 or R1 alone), cost {:.1}:\n{s}",
        dp.best(&g)
    );
    assert!(same(dp.best(&g), brute(&g, g.full()).unwrap()));
    assert!(g.edge_between(0b0011, 0b0100) && !g.edge_between(0b0001, 0b0100));
}

pub fn counts_table(rng: &mut Rng, n: usize) {
    println!("search effort at n={n} (candidate pairs examined; useful = csg-cmp pairs):");
    println!(
        "  {:<7} {:>10} {:>10} {:>10} {:>10} {:>11} {:>11}",
        "shape", "useful", "DPsize", "DPsub", "DPccp", "TD-naive", "TD-branch"
    );
    for shape in [
        Shape::Chain,
        Shape::Cycle,
        Shape::Star,
        Shape::Clique,
        Shape::Random,
    ] {
        let g = gen_query(rng, shape, n).to_graph();
        let (size, sub, ccp) = (dp_size(&g), dp_sub(&g), dp_ccp(&g));
        let (tn, tb) = (top_down(&g, false), top_down(&g, true));
        println!(
            "  {:<7} {:>10} {:>10} {:>10} {:>10} {:>11} {:>11}",
            format!("{shape:?}"),
            ccp.pairs,
            size.checks,
            sub.checks,
            ccp.checks,
            tn.2,
            tb.2
        );
        assert!(ccp.checks <= size.checks.min(sub.checks));
    }
}

pub fn quality_table(rng: &mut Rng) {
    println!(
        "plan quality, n=12, mean cost ratio to the optimum over 10 queries per shape (1.00 = optimal):"
    );
    println!(
        "  {:<7} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "shape", "GOO", "IDP-3", "IDP-5", "linear", "adaptive"
    );
    for shape in SHAPES {
        let mut r = [0.0f64; 5];
        for _ in 0..10 {
            let q = gen_query(rng, shape, 12);
            let g = q.to_graph();
            let opt = dp_ccp(&g).best(&g);
            for (k, c) in [
                goo(&q),
                idp(&q, 3),
                idp(&q, 5),
                linearized(&q),
                adaptive(&q).0,
            ]
            .into_iter()
            .enumerate()
            {
                r[k] += c / opt / 10.0;
            }
        }
        println!(
            "  {:<7} {:>8.2} {:>8.2} {:>8.2} {:>8.2} {:>8.2}",
            format!("{shape:?}"),
            r[0],
            r[1],
            r[2],
            r[3],
            r[4]
        );
    }
}

pub fn large_table(rng: &mut Rng) {
    println!(
        "large queries: cost relative to the best heuristic on that query (1.00 = best), and milliseconds:"
    );
    println!(
        "  {:<7} {:>4} | {:>14} {:>14} {:>14} {:>14}",
        "shape", "n", "GOO", "IDP-4", "linearised", "adaptive"
    );
    for shape in [Shape::Chain, Shape::Cycle, Shape::Star, Shape::Random] {
        for n in [50usize, 100, 200] {
            let q = gen_query(rng, shape, n);
            let mut res: Vec<(f64, u128)> = Vec::new();
            for f in [
                goo as fn(&Query) -> f64,
                |q| idp(q, 4),
                linearized,
                |q| adaptive(q).0,
            ] {
                let t = Instant::now();
                let c = f(&q);
                res.push((c, t.elapsed().as_millis()));
            }
            let best = res.iter().map(|r| r.0).fold(INF, f64::min);
            assert!(
                res.iter().all(|r| r.0.is_finite() && r.0 > 0.0),
                "{shape:?} n={n}: {:?}",
                res.iter().map(|r| r.0).collect::<Vec<_>>()
            );
            let cell = |r: &(f64, u128)| format!("{:>7.2} {:>4}ms", r.0 / best, r.1);
            println!(
                "  {:<7} {:>4} | {:>14} {:>14} {:>14} {:>14}",
                format!("{shape:?}"),
                n,
                cell(&res[0]),
                cell(&res[1]),
                cell(&res[2]),
                cell(&res[3])
            );
        }
    }
}
