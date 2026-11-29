//! The demo: rewrites the hand-written queries and prints each one before and after, then runs every check (the same
//! ones `cargo test` runs) and prints what each found.
//!    Run: cargo run --release -p cb-query-rewrite-rules-magic-sets

use query_rewrite_rules_magic_sets::checks;

fn main() {
    println!("== 1. rewrite demos (before -> after, executed on one fixed database) ==");
    let (d, e, p) = checks::demo_database();
    println!("fixed database: |D|={d} |E|={e} |P|={p}");
    let demos = checks::rewrite_demos();
    for demo in &demos {
        println!(
            "\n-- {}\nBEFORE (work {}, {} rows)\n{}AFTER  (work {}, {} passes; fired: {})\n{}",
            demo.name,
            demo.work_before,
            demo.rows,
            demo.before,
            demo.work_after,
            demo.passes,
            demo.fired
                .iter()
                .filter(|(_, n)| *n > 0)
                .map(|(k, n)| format!("{k} x{n}"))
                .collect::<Vec<_>>()
                .join(", "),
            demo.after
        );
    }

    println!("\n== 2. 500 random databases x random query graphs: results must not change ==");
    let r = checks::random_queries();
    println!(
        "{} queries: {} non-empty results, {} rewritten, executor work {} -> {} ({} queries did more work)",
        r.queries, r.nonempty, r.changed, r.work_before, r.work_after, r.worse
    );
    println!("rule firing counts (demos + random):");
    for (class, name, n) in checks::rule_firings(&demos, &r) {
        println!("  class {class} {name:<15} {n}");
    }

    println!("\n== 3. termination guard ==");
    let (name, verdict) = checks::termination_guard();
    println!("bad oscillating rule on '{name}': {verdict:?}");

    println!("\n== 4. magic sets: recursive ancestor query anc(s, Y) ==");
    let (w_full, w_magic) = checks::magic_sparse_demo();
    println!("source 30: full closure work {w_full} vs magic-set work {w_magic}");
    let (sum_full, sum_magic) = checks::magic_random_graphs();
    println!(
        "500 random graphs (cycles, self-loops, isolated sources): answers equal full evaluation and DFS oracle; work {sum_full} -> {sum_magic}"
    );

    println!(
        "\n== 5. magic set for a correlated COUNT view (COUNT bug: empty groups must be 0) =="
    );
    let c = checks::magic_count_view();
    println!(
        "500 databases: counts equal; {} departments with COUNT 0 kept; rows touched {} -> {}",
        c.zeros, c.rows_full, c.rows_magic
    );
    println!("\nall checks passed");
}
