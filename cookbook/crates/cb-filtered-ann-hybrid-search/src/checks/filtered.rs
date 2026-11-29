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
    // Hindsight figures, printed only: they compare each query with the plan that turned out cheapest for that one
    // query, which no planner can know in advance (a bucket average hides whether this query is a lucky one).
    let (mut worst_hind, mut worst_eligible_hind) = (0.0f64, 0.0f64);
    let (mut total_chosen, mut recall_sum, mut cnt) = (0.0, 0.0, 0);
    // What each plan would cost if it were used for every query, and whether calibration let the planner use it in
    // every bucket these queries hit.
    let plans = [Plan::Pre, Plan::Post, Plan::In];
    let mut total_fixed = [0.0f64; 3];
    let mut eligible_everywhere = [true; 3];
    let mut chosen_count: std::collections::BTreeMap<String, usize> = Default::default();
    for _ in 0..300 {
        let (f, q) = (random_filter(&mut rng), c.query_vec(&mut rng));
        let matches = e.ix.resolve(&c, &f).len() as f64;
        let sel = matches / c.n() as f64;
        let (truth, pre_cost) = e.pre(&q, &f, K);
        let mut costs = vec![];
        for plan in plans {
            let (got, mut cost) = e.run(plan, &q, &f, sel);
            assert!(
                got.iter().all(|&i| f.matches(&c.rows[i])),
                "{plan:?} returned a row that violates {f:?}"
            );
            assert!(got.len() <= K);
            if got.len() < K.min(truth.len()) && plan != Plan::Pre {
                cost += pre_cost; // engine notices the short result and falls back to exact pre-filtering
            }
            let feasible = recall(&got, &truth) >= 0.8;
            costs.push((plan, cost, feasible, got));
        }
        if truth.is_empty() {
            continue;
        }
        let at = slot(&f, sel);
        let cheapest = |allowed: &dyn Fn(Plan) -> bool| {
            costs
                .iter()
                .filter(|c| c.2 && allowed(c.0))
                .map(|c| c.1)
                .min()
                .unwrap()
                .max(1) as f64
        };
        let eligible_hind = cheapest(&|p| planner.eligible(p, at));
        let hindsight = cheapest(&|_| true);
        let pick = planner.choose(at, matches);
        *chosen_count.entry(format!("{pick:?}")).or_default() += 1;
        let (_, cost, _, got) = costs.iter().find(|c| c.0 == pick).cloned().unwrap();
        worst_eligible_hind = worst_eligible_hind.max(cost as f64 / eligible_hind);
        worst_hind = worst_hind.max(cost as f64 / hindsight);
        for (j, &plan) in plans.iter().enumerate() {
            total_fixed[j] += costs[j].1 as f64;
            eligible_everywhere[j] &= planner.eligible(plan, at);
        }
        total_chosen += cost as f64;
        recall_sum += recall(&got, &truth);
        cnt += 1;
    }
    let fixed: Vec<String> = plans
        .iter()
        .enumerate()
        .map(|(j, p)| {
            let note = if eligible_everywhere[j] {
                ""
            } else {
                " (not eligible everywhere)"
            };
            format!(
                "always-{} {:.0}{note}",
                format!("{p:?}").to_lowercase(),
                total_fixed[j] / cnt as f64
            )
        })
        .collect();
    println!(
        "\nplanner on 300 held-out queries: picks {chosen_count:?}; mean cost {:.0} vs {}; mean recall of chosen {:.3}",
        total_chosen / cnt as f64,
        fixed.join(", "),
        recall_sum / cnt as f64
    );
    println!(
        "hindsight, printed only: worst per-query cost ratio vs the cheapest plan that was eligible and worked for that query {worst_eligible_hind:.2}x, vs any plan that worked {worst_hind:.1}x"
    );
    for (j, plan) in plans.iter().enumerate() {
        if eligible_everywhere[j] {
            assert!(
                total_chosen < total_fixed[j],
                "planning should beat always-{plan:?} on average ({:.0} vs {:.0})",
                total_chosen / cnt as f64,
                total_fixed[j] / cnt as f64
            );
        }
    }
    assert!(recall_sum / cnt as f64 >= 0.9);
}
