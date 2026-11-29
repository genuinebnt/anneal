//! The demo: runs every check (the same ones `cargo test` runs) and prints what each found: the chunk size, block
//! pruning, the cardinality table, the galloping probe counts and the random workloads' counters.
//!    Run: cargo run --release -p cb-tsm-time-series-engine

use tsm_time_series_engine::Rng;
use tsm_time_series_engine::checks::{self, POSTINGS_PAIRS, SEED, WORKLOADS};

fn main() {
    let mut rng = Rng::new(SEED);
    checks::regex_and_matchers();
    println!("regex + matcher semantics: ok");
    checks::postings(&mut rng);
    println!("postings intersect/union/difference vs BTreeSet on {POSTINGS_PAIRS} pairs: ok");
    let bytes = checks::chunk_codec(&mut rng);
    println!(
        "chunk codec round trips; 1000 regular constant samples = {bytes} bytes ({:.2} bytes/sample vs 16 raw)",
        bytes as f64 / 1000.0
    );
    checks::semantics();
    println!("semantics demo (counter reset rate, staleness, retention floor): ok");

    let (scanned, total) = checks::block_pruning();
    println!("\nblock index pruning: query over 2 of 20 blocks scanned {scanned}/{total} blocks");

    let c = checks::cardinality();
    println!("\ncardinality: series count multiplies across label dimensions");
    for s in &c.steps {
        println!(
            "  {:<34} series {:>6} (+{:>5})  index entries {:>7}",
            s.label, s.series, s.added, s.index_entries
        );
    }
    println!("  per-label distinct values: {:?}", c.per_label);
    println!(
        "  max_series=450: accepted 450 series, rejected 550 new ones, existing series still writable"
    );

    println!("\ngalloping intersect vs linear merge (probe counts, not time):");
    println!(
        "{:>10} {:>10} {:>14} {:>14}",
        "small", "big", "gallop probes", "linear steps"
    );
    for r in checks::gallop() {
        println!(
            "{:>10} {:>10} {:>14} {:>14}",
            r.small, r.big, r.probes, r.linear
        );
    }

    let w = checks::workloads();
    println!("\n{WORKLOADS} random workloads vs brute-force oracle: all equal");
    println!("  {:?}", w.stats);
    println!("  out-of-order head writes absorbed: {}", w.ooo);
    println!("\nall tsm_time_series_engine checks passed");
}
