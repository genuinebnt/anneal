//! The report: runs every check in the old order, on one seeded generator, and prints what each one found.
//! Run: cargo run --release -p cb-abstract-interpretation-intervals

use abstract_interpretation_intervals::checks::{self, Rng};

fn main() {
    let mut rng = Rng::new(checks::SEED);
    println!("== Galois connection and the reduced product ==");
    print!("{}", checks::galois());
    let pairs = checks::local_soundness(&mut rng);
    println!(
        "  local soundness (op, guards, widening bound) held for 4 domains x {pairs} random set pairs"
    );

    checks::fuel_regression();

    println!("\n== widening and narrowing on a counting loop ==");
    print!("{}", checks::widening());

    println!(
        "\n== hand-written programs: how many checks does each domain prove? (proven/total) =="
    );
    println!(
        "  {:<34} {:>10} {:>10} {:>10} {:>18}",
        "program", "interval", "sign", "parity", "interval x parity"
    );
    for row in checks::domain_table() {
        let cell = |(s, t): (usize, usize)| format!("{s}/{t}");
        println!(
            "  {:<34} {:>10} {:>10} {:>10} {:>18}",
            row.name,
            cell(row.proven[0]),
            cell(row.proven[1]),
            cell(row.proven[2]),
            cell(row.proven[3])
        );
    }

    println!("\n== relational sketch: difference bound matrices (zones) ==");
    print!("{}", checks::zones());
    let (sat_cases, unsat_cases) = checks::zones_closure(&mut rng);
    println!(
        "  closure == brute force on {sat_cases} satisfiable and {unsat_cases} unsatisfiable random constraint sets"
    );

    let r = checks::random_programs(&mut rng);
    println!(
        "\n== {} random programs: soundness against concrete runs, termination, precision ==",
        r.programs
    );
    println!(
        "  {} observed values were all inside the inferred abstractions; {} concrete run-time errors all happened at alarmed sites",
        r.observed, r.errors
    );
    println!(
        "  widening terminated on all {} programs (fuse never tripped); without widening the fuse tripped {} times (and stayed sound)",
        r.programs, r.fuse_without_widening
    );
    println!(
        "\n  checks proven safe out of {} (ovf {}, div {}, oob {}):",
        r.checks, r.checks_by_kind[0], r.checks_by_kind[1], r.checks_by_kind[2]
    );
    println!(
        "  {:<24} {:>8} {:>8} {:>8} {:>8}",
        "domain", "total", "overflow", "div0", "bounds"
    );
    let names = [
        "interval (thr+narrow)",
        "sign",
        "parity",
        "interval x parity",
    ];
    println!(
        "  {:<24} {:>8} {:>8} {:>8} {:>8}",
        "interval (plain widen)", r.proven[1], "-", "-", "-"
    );
    for (i, n) in names.iter().enumerate() {
        println!(
            "  {:<24} {:>8} {:>8} {:>8} {:>8}",
            n,
            r.proven[[0, 2, 3, 4][i]],
            r.proven_by_kind[i][0],
            r.proven_by_kind[i][1],
            r.proven_by_kind[i][2]
        );
    }
    println!("\nall assertions passed");
}
