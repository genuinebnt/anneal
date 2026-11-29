//! The demo: runs every check (the same ones `cargo test` runs) and prints what each found: the script runner, the
//! generated corpus, the oracles on the correct engine, the bugs found and reduced, and the coverage campaigns.
//!    Run: cargo run --release -p cb-consistent-snapshots-sql-logic-tests

use consistent_snapshots_sql_logic_tests::checks::{self, CORRECT_ENGINE_QUERIES, PARSER_QUERIES};

fn main() {
    checks::oracle_blind_spot();
    println!(
        "shared evaluator pinned by explicit truth-table checks (differential testing cannot test code both sides share)"
    );
    checks::parser();
    println!(
        "parser: {PARSER_QUERIES} random queries survive print -> parse; precedence as in SQL"
    );

    let s = checks::scripts();
    println!(
        "sqllogictest runner: 17 records pass on both engines (1 skipif/onlyif skip each); 4 planted script errors reported by line"
    );
    for (bug, n) in &s.caught {
        println!(
            "generated corpus (400 queries, {} hashed results): {bug} fails {n} of them",
            s.hashed
        );
    }

    let nonempty = checks::correct_engine();
    println!(
        "correct engine: {CORRECT_ENGINE_QUERIES} random queries pass differential, TLP and NoREC ({nonempty} with non-empty results)"
    );

    let lines = checks::find_and_reduce();
    println!(
        "\n{:>20} {:>13} {:>10} {:>16} {:>16}",
        "injected bug", "oracle", "found at", "rows before->after", "pred before->after"
    );
    for l in &lines {
        println!(
            "{:>20} {:>13} {:>10} {:>10} -> {:<4} {:>10} -> {}",
            l.bug, l.oracle, l.found_at, l.rows_before, l.rows_after, l.pred_before, l.pred_after
        );
        if let Some(repro) = &l.repro {
            println!("      repro: {repro}");
        }
    }

    let (guided, unguided) = checks::coverage_guidance();
    println!(
        "coverage after 3000 queries, summed over 5 seeds: guided mutation {guided} features, shallow random generator {unguided}"
    );
    println!("all checks passed");
}
