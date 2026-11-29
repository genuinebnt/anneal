//! The demo: prints the generated Rust and the bytecode for one join query, then runs every check (the same ones
//! `cargo test` runs) and prints what each found, the dispatch counts and the throughput of every engine.
//!    Run: cargo run --release -p cb-query-compilation-data-centric-codegen

use query_compilation_data_centric_codegen::checks::{self, Dispatch, THROUGHPUT_ROWS, Throughput};
use query_compilation_data_centric_codegen::{demo_join_bytecode, demo_join_source};

fn print_dispatch(tables: &[Dispatch]) {
    for t in tables {
        println!(
            "\ndispatches per scanned fact row, {}:        indirect calls   interpreter switches",
            t.name
        );
        for (n, (i, s)) in &t.rows {
            println!("  {n:<30} {i:>26.3} {s:>20.3}");
        }
        println!(
            "  {:<30} {:>26.3} {:>20.3}   (by construction, not measured)",
            "generated Rust (native)", 0.0, 0.0
        );
    }
}

fn print_throughput(blocks: &[Throughput]) {
    for b in blocks {
        println!(
            "\nthroughput, {}, {THROUGHPUT_ROWS} rows, best of 3 (timings are printed, never asserted):",
            b.name
        );
        for (label, mrows) in &b.speeds {
            println!("  {label:<30} {mrows:>8.1} M rows/s");
        }
    }
}

fn main() {
    checks::semantics_checks();

    println!(
        "generated Rust for: SELECT d.c2, COUNT(*), SUM(t.c1+d.c1) FROM t JOIN d ON d.c0=t.c0 WHERE t.c2<60 AND d.c1<40 GROUP BY d.c2\n"
    );
    print!("{}", demo_join_source());
    let (code, regs) = demo_join_bytecode();
    println!(
        "\nthe same plan as register bytecode ({} instructions, {} registers):",
        code.len(),
        regs
    );
    for (i, insn) in code.iter().enumerate() {
        println!("  {i:>3}  {insn}");
    }
    println!();

    let d = checks::differential(500);
    println!(
        "differential: {} random queries ({} with hash joins, {} with aggregation, {} with non-empty results, {} changed by the optimiser)",
        d.cases, d.with_join, d.with_agg, d.nonempty, d.folded
    );
    println!(
        "  oracle == volcano == vectorized == closures == bytecode on every one; both generated sources pass the structural check"
    );

    let m = checks::mutation_checks();
    println!(
        "injected unsound fold (x*0 -> 0): detected by {} of {} random queries, first at seed {}",
        m.caught, m.tried, m.first_seed
    );
    println!(
        "structural checker rejects: an undeclared register, a missing brace, a probe of a table that was never built"
    );

    let p = checks::predicate_order();
    println!(
        "\npredicate ordering by cost/(1-selectivity): conjunct evaluations {} -> {}, expression nodes {} -> {}",
        p.evals_written, p.evals_ordered, p.nodes_written, p.nodes_ordered
    );

    print_dispatch(&checks::dispatch_table());
    print_throughput(&checks::throughput(THROUGHPUT_ROWS));
}
