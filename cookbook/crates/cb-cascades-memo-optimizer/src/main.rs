//! The demo: prints the EXPLAIN of a four-table query and the memo of a 3-clique, then runs every check (the same ones
//! `cargo test` runs) and prints what each found: memo sizes, the random queries and the interesting orders.
//!    Run: cargo run --release -p cb-cascades-memo-optimizer

use cascades_memo_optimizer::checks::{self, RANDOM_QUERIES};

fn main() {
    let d = checks::demo();
    println!(
        "== EXPLAIN: t0 JOIN t1 JOIN t2 JOIN t3, filters on t0.c0 and t3.c2, ORDER BY t1.c0 =="
    );
    print!("{}", d.explain);
    println!(
        "  search: {} groups, {} logical exprs, {} tasks, {} rule firings, {} physical exprs costed, {} pruned ({:?})",
        d.groups, d.exprs, d.tasks, d.rule_fires, d.costed, d.pruned, d.elapsed
    );
    println!(
        "\n== the memo of a 3-clique (7 groups, expressions are group references) ==\n{}",
        d.clique_memo
    );

    println!("\n== (b) memo size: groups of an n-way join, and brute-force tree counts ==");
    println!(
        "  {:>2} {:>9} {:>10} {:>9} {:>10} {:>14} {:>14}",
        "n", "clique", "2^n-1", "chain", "n(n+1)/2", "exprs (clique)", "costed pr/full"
    );
    for r in checks::counts_and_closed_forms() {
        let n = r.n;
        println!(
            "  {n:>2} {:>9} {:>10} {:>9} {:>10} {:>14} {:>6}/{:<7}",
            r.clique_groups,
            (1usize << n) - 1,
            r.chain_groups,
            n * (n + 1) / 2,
            r.clique_exprs,
            r.costed_pruned,
            r.costed_full
        );
    }
    println!(
        "  brute-force tree counts: clique 12/120/1680 (n=3,4,5), chain 40/224 (n=4,5): match the closed forms"
    );

    let r = checks::random_queries();
    println!(
        "\n== {RANDOM_QUERIES} random queries (400 with n in 2..=5 vs brute force, 40 with n = 6) =="
    );
    println!(
        "  optimum == brute force on 400 queries ({} join trees enumerated); executed results == naive reference on {RANDOM_QUERIES}",
        r.trees_total
    );
    println!(
        "  physical expressions costed: pruned {} vs unpruned {} ({:.1}% fewer); tasks {} vs {}",
        r.costed_pruned,
        r.costed_full,
        100.0 * (1.0 - r.costed_pruned as f64 / r.costed_full as f64),
        r.tasks_pruned,
        r.tasks_full
    );
    println!(
        "  chosen plans: {} MergeJoins, {} Sort enforcers across {} ordered queries ({:?})",
        r.merges, r.sorts, r.ordered, r.elapsed
    );

    let i = checks::interesting_orders();
    println!("\n== (f) interesting orders vs the Sort enforcer ==");
    for (label, explain) in &i.plans {
        println!("  {label}:\n{explain}");
    }
    println!(
        "  cost without order {:.0}, with t0.c1 order {:.0}: difference {:.0} = sort({:.0})",
        i.cost_unordered,
        i.cost_c1,
        i.cost_c1 - i.cost_unordered,
        i.out_rows
    );
    println!("\nall cascades_memo_optimizer checks passed");
}
