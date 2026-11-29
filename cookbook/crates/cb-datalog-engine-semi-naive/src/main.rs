//! The demo: runs every check (the same ones `cargo test` runs) and prints what each found: the worked programs, the
//! rejections, the random programs against the oracle, and the work counters on a long chain.
//!    Run: cargo run --release -p cb-datalog-engine-semi-naive

use datalog_engine_semi_naive::checks::{self, RANDOM_PROGRAMS, RINGS};

fn main() {
    let e = checks::examples();
    println!(
        "transitive closure: {} path facts in {} rounds, indexes {:?}",
        e.path_facts, e.path_rounds, e.path_indexes
    );
    println!(
        "same generation: sg has {} facts; (frank,gina) cousins: yes; (frank,erin): no",
        e.sg_facts
    );
    println!(
        "points-to: pts(g,o1) via the heap field f; e aliases a through d: {} pts facts",
        e.pts_facts
    );
    println!(
        "access control: carol inherits 3 permissions via groups, the deny removes one => count 2"
    );
    println!(
        "aggregates: cheapest widget costs 25 from bolt; best/2 joins on the min (strata chain)"
    );

    checks::rejections();
    println!(
        "rejected: unstratifiable, unsafe, non-ground fact, arity clash, syntax error; {RINGS} random rings rejected iff negative edge"
    );

    let r = checks::random_programs();
    println!(
        "{RANDOM_PROGRAMS} random programs ({} with negation, {} with aggregates, {} oracle facts): naive == semi-naive == brute-force oracle",
        r.with_neg, r.with_agg, r.facts_out
    );
    println!(
        "  rounds naive {} vs semi-naive {}; tuples fetched naive {} vs semi-naive {}",
        r.naive_rounds, r.semi_rounds, r.naive_work, r.semi_work
    );
    println!(
        "  magic sets: {} goals answered identically, {} not rewritable (negation/aggregate in the way)",
        r.magic_ok, r.magic_skipped
    );

    let w = checks::work_saved();
    println!("\nchain of 80 nodes (3160 path facts):");
    println!(
        "{:>12} {:>8} {:>8} {:>12} {:>12}",
        "rule shape", "mode", "rounds", "tuples read", "derived"
    );
    for row in &w.rows {
        println!(
            "{:>12} {:>8} {:>8} {:>12} {:>12}",
            row.shape, row.mode, row.rounds, row.work, row.derived
        );
    }
    println!(
        "magic sets, goal ?- path(70,X) (adornment {}): {} answers; facts derived {} (magic) vs {} (full), tuples read {} vs {}",
        w.adornment, w.answers, w.derived_magic, w.derived_full, w.work_magic, w.work_full
    );
    println!("all checks passed");
}
