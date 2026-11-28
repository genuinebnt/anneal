//! The demo's tour of the optimizer, sections 1 to 6: statistics, estimates against true counts, the rewrite rules,
//! access paths, join algorithms and join ordering with EXPLAIN. Each section builds its text and returns it, so the
//! binary prints it and the tests can run it. The asserts inside are part of the checks: a section panics if the
//! optimizer gets something wrong that it shows.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::catalog::{Catalog, ColRef};
use crate::checks::{actual_count, count_ops, hash_builds_smaller, uses_index};
use crate::data::{Db, shop_db};
use crate::estimate::q_error;
use crate::exec::{run, sorted};
use crate::explain::{describe, explained, show_logical};
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, and_all, and2, bin, col, or2};
use crate::join_graph::{Ctx, build_graph};
use crate::join_order::{Shape, dp, greedy, optimize};
use crate::logical::{Query, naive_logical};
use crate::physical::{
    CPU_OP, Op, Plan, RAND_PAGE, cheapest_of, index_scan, join_candidates, leaf_plans, pages,
    project_plan, seq_scan,
};
use crate::rules::{PHASE1, PHASE2, rewrite};
use crate::util::{NULL, Rng};

/// Appends one line to `out`, like `println!` does to stdout.
macro_rules! say {
    ($out:expr, $($arg:tt)*) => {
        writeln!($out, $($arg)*).unwrap()
    };
}

/// The four-table shop the demo plans over: users, orders, products and shipments, generated from a fixed seed.
pub fn shop() -> Db {
    shop_db(&mut Rng::new(0xC0FFEE_u64))
}

/// The demo's four-table query: users, orders, products and shipments, three join predicates, four filters (one of
/// them always true, one with arithmetic to fold).
fn four_table_query() -> Query {
    let (users, orders, products, ships) = (0, 1, 2, 3);
    Query {
        tables: vec![users, orders, products, ships],
        pred: and_all(&[
            bin(BinOp::Eq, col(0, 0), col(1, 1)),
            bin(BinOp::Eq, col(1, 2), col(2, 0)),
            bin(BinOp::Eq, col(3, 1), col(1, 0)),
            eq(col(0, 2), 7),
            lt(col(2, 1), 3),
            bin(BinOp::Eq, Lit(1), Lit(1)),
            gt(col(3, 2), 10),
            bin(BinOp::Gt, col(1, 3), bin(BinOp::Add, Lit(100), Lit(50))),
        ]),
        out: vec![
            ColRef { t: 0, c: 0 },
            ColRef { t: 1, c: 3 },
            ColRef { t: 2, c: 2 },
            ColRef { t: 3, c: 2 },
        ],
    }
}

fn gt(a: Expr, v: i64) -> Expr {
    bin(BinOp::Gt, a, Lit(v))
}
fn lt(a: Expr, v: i64) -> Expr {
    bin(BinOp::Lt, a, Lit(v))
}
fn eq(a: Expr, v: i64) -> Expr {
    bin(BinOp::Eq, a, Lit(v))
}

/// Section 1: the statistics ANALYZE collected, one line per column.
pub fn statistics(db: &Db) -> String {
    let mut out = String::new();
    let cat = &db.cat;
    for tm in &cat.tables {
        for (c, name) in tm.cols.iter().enumerate() {
            let s = &tm.stats[c];
            say!(
                out,
                "  {:>10}.{:<10} rows={:>5} ndv={:>5} range=[{},{}] null={:.2} mcv={}",
                tm.name,
                name,
                tm.rows,
                s.ndv,
                s.min,
                s.max,
                s.null_frac,
                s.mcv.len()
            );
        }
    }
    out
}

/// Section 2: estimated against true row counts (q-error), on uniform, correlated, skewed and joined data. Also
/// returns the q-error of the correlated case, which the verification summary repeats.
pub fn estimation(db: &Db) -> (String, f64) {
    let mut out = String::new();
    let cat = &db.cat;
    let (users, orders) = (0, 1);
    let no_mcv = Catalog {
        use_mcv: false,
        ..cat.clone()
    };
    let uniform: Vec<(&str, usize, Expr)> = vec![
        ("orders.amount = 500", orders, eq(col(1, 3), 500)),
        ("orders.amount < 250", orders, lt(col(1, 3), 250)),
        (
            "orders.amount BETWEEN 100 AND 400",
            orders,
            and2(
                bin(BinOp::Ge, col(1, 3), Lit(100)),
                bin(BinOp::Le, col(1, 3), Lit(400)),
            ),
        ),
        (
            "amount < 300 AND product_id < 100 (independent)",
            orders,
            and2(lt(col(1, 3), 300), lt(col(1, 2), 100)),
        ),
        (
            "amount < 100 OR product_id < 50",
            orders,
            or2(lt(col(1, 3), 100), lt(col(1, 2), 50)),
        ),
        (
            "product_id IN (1,2,3,4,5,6,7,8,9,10)",
            orders,
            In(Box::new(col(1, 2)), (1..=10).collect()),
        ),
        ("users.age > 50 (5% NULLs)", users, gt(col(0, 1), 50)),
    ];
    let mut worst_uniform: f64 = 1.0;
    for (name, t, e) in &uniform {
        let (est, act) = (
            cat.tables[*t].rows as f64 * cat.sel(e),
            actual_count(db, *t, e),
        );
        let q = q_error(est, act);
        worst_uniform = worst_uniform.max(q);
        say!(
            out,
            "  uniform   {name:<50} est={est:>8.1} actual={act:>7.0} q-error={q:.2}"
        );
    }
    assert!(
        worst_uniform <= 1.5,
        "uniform independent data should be within q-error 1.5, got {worst_uniform}"
    );
    say!(
        out,
        "  -> bound on uniform data: q-error <= 1.5 (worst {worst_uniform:.2})"
    );

    let corr = and2(eq(col(0, 2), 3), eq(col(0, 3), 3 * 5 + 1));
    let (est, act) = (5000.0 * cat.sel(&corr), actual_count(db, users, &corr));
    let q_corr = q_error(est, act);
    say!(
        out,
        "  CORRELATED country=3 AND city=16 (city implies country): est={est:.1} actual={act:.0} q-error={q_corr:.1}  <- independence assumption fails"
    );
    assert!(q_corr > 10.0);
    let hot = eq(col(0, 4), 0);
    let (est_u, est_m, act) = (
        5000.0 * no_mcv.sel(&hot),
        5000.0 * cat.sel(&hot),
        actual_count(db, users, &hot),
    );
    say!(
        out,
        "  SKEWED    tier = 0 (Zipf hot value): uniform est={est_u:.0} (q={:.1}), with MCV est={est_m:.0} (q={:.2}), actual={act:.0}",
        q_error(est_u, act),
        q_error(est_m, act)
    );
    assert!(q_error(est_u, act) > 5.0 && q_error(est_m, act) < 1.3);

    let jq = Query {
        tables: vec![users, orders],
        pred: and_all(&[bin(BinOp::Eq, col(0, 0), col(1, 1)), lt(col(1, 3), 300)]),
        out: vec![ColRef { t: 0, c: 0 }],
    };
    let jp = optimize(&jq, cat).expect("a valid query");
    let jact = run(&jp, db).len() as f64;
    let jest = jp.kids[0].rows;
    say!(
        out,
        "  JOIN users x orders ON id=user_id AND amount<300: est={jest:.0} actual={jact:.0} q-error={:.2}  (sel = 1/max(ndv_l, ndv_r))",
        q_error(jest, jact)
    );
    assert!(q_error(jest, jact) <= 2.0);
    (out, q_corr)
}

/// Section 3: the four-table query before and after the rewrite rules, with how often each rule fired.
pub fn rewrite_rules(db: &Db) -> String {
    let mut out = String::new();
    let cat = &db.cat;
    let naive = naive_logical(&four_table_query());
    let mut fired = BTreeMap::new();
    let p1 = rewrite(&naive, &PHASE1, cat, &mut fired);
    let p2 = rewrite(&p1, &PHASE2, cat, &mut fired);
    let (mut s_before, mut s_after) = (String::new(), String::new());
    show_logical(&naive, cat, 1, &mut s_before);
    show_logical(&p2, cat, 1, &mut s_after);
    say!(
        out,
        "before:\n{s_before}after (rules fired: {fired:?}):\n{s_after}"
    );
    out
}

/// Section 4: where IndexScan stops beating SeqScan as a range predicate on `orders.amount` widens.
pub fn access_paths(db: &Db) -> String {
    let mut out = String::new();
    let cat = &db.cat;
    let orders = 1;
    let amount = ColRef { t: orders, c: 3 };
    let mut flipped_at = None;
    for hi in [1, 2, 3, 5, 8, 10, 20, 50, 200, 1000] {
        let seq = seq_scan(cat, orders).cost + 20000.0 * cat.sel(&lt(col(1, 3), hi + 1)) * CPU_OP;
        let ix = index_scan(cat, orders, 3, 1, hi);
        let pick = &leaf_plans(cat, orders, &[bin(BinOp::Le, Col(amount), Lit(hi))]);
        let choice = cheapest_of(pick.clone());
        let name = if uses_index(&choice) {
            "IndexScan"
        } else {
            "SeqScan"
        };
        if name == "SeqScan" && flipped_at.is_none() {
            flipped_at = Some(ix.rows);
        }
        say!(
            out,
            "  amount <= {hi:<4} est rows={:>7.0} (sel {:.3}%)  seq={seq:>6.1} index={:>6.1}  -> {name}",
            ix.rows,
            100.0 * ix.rows / 20000.0,
            ix.cost
        );
    }
    let sel_plan = cheapest_of(leaf_plans(
        cat,
        orders,
        &[bin(BinOp::Le, Col(amount), Lit(2))],
    ));
    let unsel_plan = cheapest_of(leaf_plans(
        cat,
        orders,
        &[bin(BinOp::Le, Col(amount), Lit(500))],
    ));
    assert!(
        uses_index(&sel_plan),
        "selective predicate must use the index"
    );
    assert!(
        !uses_index(&unsel_plan),
        "unselective predicate must use SeqScan"
    );
    say!(
        out,
        "  crossover near {:.0} matching rows (~pages/RAND_PAGE = {:.0}+); selective -> IndexScan, unselective -> SeqScan: OK",
        flipped_at.unwrap_or(0.0),
        pages(cat, orders) / RAND_PAGE
    );
    out
}

/// Section 5: the three join algorithms costed both ways round, and a merge join that needs no sort because its
/// inputs come from an index (an interesting order).
pub fn join_algorithms(db: &Db) -> String {
    let mut out = String::new();
    let cat = &db.cat;
    let (users, orders, products) = (0, 1, 2);
    let big = seq_scan(cat, orders);
    let small = seq_scan(cat, products);
    let pred = vec![bin(BinOp::Eq, col(1, 2), col(2, 0))];
    for (l, r, tag) in [
        (&big, &small, "probe=orders build=products"),
        (&small, &big, "probe=products build=orders"),
    ] {
        for c in join_candidates(l, r, &pred, 20000.0) {
            say!(
                out,
                "  {tag:<30} {:<12} cost={:>9.1}",
                describe(&c, cat).split(' ').next().unwrap(),
                c.cost
            );
        }
    }
    let cands: Vec<Plan> = join_candidates(&big, &small, &pred, 20000.0)
        .into_iter()
        .chain(join_candidates(&small, &big, &pred, 20000.0))
        .collect();
    let best_hash = cands
        .iter()
        .filter(|c| matches!(c.op, Op::HashJoin { .. }))
        .min_by(|a, b| a.cost.total_cmp(&b.cost))
        .unwrap();
    assert!(
        best_hash.kids[1].rows < best_hash.kids[0].rows,
        "hash join must build on the smaller input"
    );
    say!(
        out,
        "  cheapest HashJoin builds on {} rows (the smaller side): OK",
        best_hash.kids[1].rows
    );
    let u_ix = index_scan(cat, users, 0, NULL + 1, i64::MAX); // ordered by users.id
    let o_ix = index_scan(cat, orders, 1, NULL + 1, i64::MAX); // ordered by orders.user_id
    let jpred = vec![bin(BinOp::Eq, col(0, 0), col(1, 1))];
    let merge_ordered = join_candidates(&u_ix, &o_ix, &jpred, 20000.0)
        .into_iter()
        .find(|c| matches!(c.op, Op::MergeJoin { .. }))
        .unwrap();
    let merge_unordered = join_candidates(
        &seq_scan(cat, users),
        &seq_scan(cat, orders),
        &jpred,
        20000.0,
    )
    .into_iter()
    .find(|c| matches!(c.op, Op::MergeJoin { .. }))
    .unwrap();
    let sorts = |p: &Plan| count_ops(p, &|o| matches!(o, Op::Sort(_)));
    assert_eq!((sorts(&merge_ordered), sorts(&merge_unordered)), (0, 2));
    say!(
        out,
        "  MergeJoin over two index-ordered inputs: {} sorts; over two heap scans: {} sorts (interesting order skips the sort)",
        sorts(&merge_ordered),
        sorts(&merge_unordered)
    );
    out
}

/// Section 6: the 4-table query ordered by bushy DP, left-deep DP and greedy GOO, the chosen plan's EXPLAIN, and its
/// result run on all three plans.
pub fn join_ordering(db: &Db) -> String {
    let mut out = String::new();
    let cat = &db.cat;
    let naive = naive_logical(&four_table_query());
    let rewritten = rewrite(&naive, &PHASE1, cat, &mut BTreeMap::new());
    let g = build_graph(&rewritten, cat);
    let ctx = Ctx::new(cat, &g);
    let bushy = dp(&ctx, Shape::Bushy, false).unwrap();
    let left = dp(&ctx, Shape::LeftDeep, false).unwrap();
    let goo = greedy(&ctx);
    say!(
        out,
        "  cost: bushy DP={:.1}  left-deep DP={:.1}  greedy={:.1}",
        bushy.cost,
        left.cost,
        goo.cost
    );
    assert!(left.cost >= bushy.cost - 1e-9 && goo.cost >= bushy.cost - 1e-9);
    let final_plan = project_plan(bushy.clone(), &g.out);
    say!(out, "EXPLAIN (optimised):\n{}", explained(&final_plan, cat));
    let res = sorted(run(&final_plan, db));
    assert_eq!(res, sorted(run(&project_plan(left, &g.out), db)));
    assert_eq!(res, sorted(run(&project_plan(goo, &g.out), db)));
    say!(
        out,
        "  executed: {} result rows; identical for bushy, left-deep and greedy plans",
        res.len()
    );
    assert!(hash_builds_smaller(&bushy));
    out
}
