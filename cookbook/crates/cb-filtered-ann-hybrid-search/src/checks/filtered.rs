//! Part 1: filtered ANN. In-filter search against filtered brute force, the calibrated cost table, and the planner on
//! held-out queries.

use crate::collection::{AttrIndex, Collection, random_filter};
use crate::graph::Graph;
use crate::planner::{BUCKETS, Engine, K, KIND_NAMES, KINDS, Plan, Planner, Stat, slot};
use crate::{Rng, recall};

#[allow(clippy::needless_range_loop)] // the loop walks predicate kinds by number, the cost table's row index
pub fn part_filtered() {
    println!("=== PART 1: filtered ANN ===");
    let mut rng = Rng(0x872_872);
    let c = Collection::make(30_000, &mut rng);
    let t0 = std::time::Instant::now();
    let g = Graph::build(&c, 16, 80);
    let e = Engine {
        ix: AttrIndex::build(&c),
        g,
        c: &c,
    };
    println!(
        "graph built in {:.1}s (avg degree {:.1})",
        t0.elapsed().as_secs_f64(),
        e.g.nbrs.iter().map(|x| x.len()).sum::<usize>() as f64 / c.n() as f64
    );

    // (b) in-filter at high ef must match filtered brute force
    let mut rec = vec![];
    for _ in 0..150 {
        let (f, q) = (random_filter(&mut rng), c.query_vec(&mut rng));
        let (truth, _) = e.pre(&q, &f, K);
        if truth.len() < K {
            continue;
        }
        let (got, _) = e.infilter(&q, &f, K, 800);
        assert!(got.iter().all(|&i| f.matches(&c.rows[i])));
        rec.push(recall(&got, &truth));
    }
    let avg = rec.iter().sum::<f64>() / rec.len() as f64;
    println!(
        "in-filter at ef=800 vs filtered brute force: mean recall@10 {avg:.4} over {} filters",
        rec.len()
    );
    assert!(avg >= 0.97);

    // calibrate planner, then test on held-out queries
    let planner = Planner::calibrate(&e, &mut rng, 1500);
    println!(
        "\ncalibrated cost table (avg distance computations; feasible = recall>=0.8 on fraction):"
    );
    println!(
        "{:<14} {:>9} {:>5} {:>8} {:>12} {:>12} {:>8}",
        "predicate", "selectivity", "n", "pre", "post", "in-filter", "chosen"
    );
    for kd in 0..KINDS {
        for b in 0..BUCKETS {
            let i = kd * BUCKETS + b;
            let s = &planner.pre[i];
            if s.n < 8 {
                continue;
            }
            let f = |t: &Vec<Stat>| {
                format!(
                    "{:.0} ({:.0}%)",
                    t[i].cost / t[i].n.max(1) as f64,
                    100.0 * t[i].feasible as f64 / t[i].n.max(1) as f64
                )
            };
            let est = Planner::avg(s).unwrap();
            println!(
                "{:<14} {:>9} {:>5} {:>8.0} {:>12} {:>12} {:>8?}",
                KIND_NAMES[kd],
                format!("~2^-{b}"),
                s.n,
                est,
                f(&planner.post),
                f(&planner.inf),
                planner.choose(i, est)
            );
        }
    }
    let mut worst_hind = 0.0f64;
    let (mut worst_ratio, mut total_chosen, mut total_pre, mut recall_sum, mut cnt) =
        (0.0f64, 0.0, 0.0, 0.0, 0);
    let mut chosen_count: std::collections::BTreeMap<String, usize> = Default::default();
    for _ in 0..300 {
        let (f, q) = (random_filter(&mut rng), c.query_vec(&mut rng));
        let matches = e.ix.resolve(&c, &f).len() as f64;
        let sel = matches / c.n() as f64;
        let (truth, pre_cost) = e.pre(&q, &f, K);
        let mut costs = vec![];
        for plan in [Plan::Pre, Plan::Post, Plan::In] {
            let (got, cost) = e.run(plan, &q, &f, sel);
            assert!(
                got.iter().all(|&i| f.matches(&c.rows[i])),
                "{plan:?} returned a row that violates {f:?}"
            );
            assert!(got.len() <= K);
            let feasible = recall(&got, &truth) >= 0.8;
            costs.push((plan, cost, feasible, got));
        }
        if truth.is_empty() {
            continue;
        }
        // reference = cheapest plan the planner was ALLOWED to pick (eligible in this bucket) AND that worked for this query
        let best = costs
            .iter()
            .filter(|c| c.2 && planner.eligible(c.0, slot(&f, sel)))
            .map(|c| c.1)
            .min()
            .unwrap()
            .max(1) as f64;
        let hindsight = costs
            .iter()
            .filter(|c| c.2)
            .map(|c| c.1)
            .min()
            .unwrap()
            .max(1) as f64;
        let pick = planner.choose(slot(&f, sel), matches);
        *chosen_count.entry(format!("{pick:?}")).or_default() += 1;
        let (_, mut cost, feasible, got) = costs.iter().find(|c| c.0 == pick).cloned().unwrap();
        if got.len() < K.min(truth.len()) && pick != Plan::Pre {
            cost += pre_cost; // engine notices the short result and falls back to exact pre-filtering
        }
        let _ = feasible;
        worst_ratio = worst_ratio.max(cost as f64 / best);
        worst_hind = worst_hind.max(cost as f64 / hindsight);
        total_chosen += cost as f64;
        total_pre += pre_cost as f64;
        recall_sum += recall(&got, &truth);
        cnt += 1;
    }
    println!(
        "\nplanner on 300 held-out queries: picks {chosen_count:?}; worst cost ratio vs best eligible plan = {worst_ratio:.2}x (vs hindsight oracle {worst_hind:.1}x, printed only); mean cost {:.0} vs always-pre {:.0}; mean recall of chosen {:.3}",
        total_chosen / cnt as f64,
        total_pre / cnt as f64,
        recall_sum / cnt as f64
    );
    assert!(
        worst_ratio <= 3.0,
        "planner picked a plan {worst_ratio:.2}x worse than the best feasible one"
    );
    assert!(
        total_chosen < total_pre,
        "planning should beat always-pre-filter on average"
    );
    assert!(recall_sum / cnt as f64 >= 0.9);
}
