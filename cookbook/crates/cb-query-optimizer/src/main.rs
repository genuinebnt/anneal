//! The demo: tours the optimizer's stages on a small shop (sections 1 to 6), then runs every check (section 7, the
//! same checks `cargo test` runs).   Run: cargo run --release -p cb-query-optimizer

use query_optimizer::{checks, demo};

fn main() {
    let db = demo::shop();

    println!("== 1. statistics (ANALYZE) ==");
    print!("{}", demo::statistics(&db));

    println!("\n== 2. cardinality estimation: estimate vs TRUE rows (q-error) ==");
    let (text, q_corr) = demo::estimation(&db);
    print!("{text}");

    println!("\n== 3. rewrite rules to fixpoint ==");
    print!("{}", demo::rewrite_rules(&db));

    println!(
        "== 4. access paths: IndexScan vs SeqScan crossover on orders.amount (20000 rows, 200 pages) =="
    );
    print!("{}", demo::access_paths(&db));

    println!("\n== 5. join algorithms and interesting orders ==");
    print!("{}", demo::join_algorithms(&db));

    println!(
        "\n== 6. join ordering on the 4-table query (DP bushy / DP left-deep / greedy GOO) =="
    );
    print!("{}", demo::join_ordering(&db));

    println!("\n== 7. verification ==");
    let checked = checks::dp_matches_brute_force();
    println!(
        "  (a) DP cost == brute-force minimum over all join trees: {checked} comparisons (n=3..5, with and without cross products) OK"
    );
    let diff = checks::optimised_matches_naive();
    println!(
        "  (b) optimised == rewritten == naive result multisets on 200 random queries ({} non-empty) OK",
        diff.nonempty
    );
    println!(
        "  (c) the first rule batch never raised estimated cost here (worst new/old ratio {:.3}) OK",
        diff.max_ratio
    );
    let g = checks::greedy_never_beats_dp();
    println!(
        "  (d) 10-table queries: greedy >= DP always; greedy strictly worse in {}/{}, mean cost ratio greedy/DP = {:.3}",
        g.worse, g.total, g.mean_ratio
    );
    println!(
        "  (e) q-error: uniform <= 1.5, joins <= 2.0, correlated = {q_corr:.1} (printed above) OK"
    );
    println!(
        "  (f) IndexScan for selective, SeqScan for unselective predicates OK    (g) hash join builds the smaller input OK"
    );
    checks::regressions();
    println!("  (h) regression checks OK");
}
