//! The demo: two optimal plans, then every check (the same ones `cargo test` runs) and the tables. One generator is
//! threaded through the later checks in a fixed order, as the single file did, so the tables come out the same on
//! every run. Timings are printed, never asserted.
//!    Run: cargo run --release -p cb-join-enumeration-dpccp-dphyp

use std::time::Instant;

use join_enumeration_dpccp_dphyp::{Rng, checks};

fn main() {
    let start = Instant::now();
    checks::demo_plan();
    checks::demo_hyper();

    let totals = checks::check_equivalence();
    println!(
        "2000 random queries (n<=10): DPsize = DPsub = DPccp = DPhyp = TD-naive = TD-branch (cost and pair counts), brute force n<=6 OK"
    );
    println!("candidate checks summed per shape:");
    println!(
        "  {:<7} {:>6} {:>11} {:>11} {:>10} {:>11} {:>11}",
        "shape", "n_q", "DPsize", "DPsub", "useful", "TD-naive", "TD-branch"
    );
    for (i, t) in totals.iter().enumerate() {
        println!(
            "  {:<7} {:>6} {:>11} {:>11} {:>10} {:>11} {:>11}",
            checks::shape_name(i),
            t[0],
            t[1],
            t[2],
            t[3],
            t[4],
            t[5]
        );
    }

    let mut rng = Rng::new(99);
    checks::check_closed_forms(&mut rng);
    println!(
        "DPccp pair counts match closed forms for n=2..12: chain (n^3-n)/6, star (n-1)2^(n-2), clique (3^n-2^(n+1)+1)/2"
    );
    for n in [4u64, 8, 12] {
        println!(
            "  n={n:>2}: chain {:>7} star {:>7} clique {:>8}",
            checks::closed_form_chain(n),
            checks::closed_form_star(n),
            checks::closed_form_clique(n)
        );
    }

    let (planned, impossible) = checks::check_hypergraphs();
    println!(
        "600 random hypergraphs: DPhyp == DPsub == brute force on {planned} plannable, correctly found no plan for {impossible}"
    );

    checks::check_heuristics(&mut rng);
    println!(
        "300 queries: GOO / IDP-3 / linearised never beat the optimum, IDP(k=n) and adaptive are exact, interval DP <= left-deep"
    );

    checks::counts_table(&mut rng, 10);
    checks::quality_table(&mut rng);
    checks::large_table(&mut rng);
    println!("total {:.1}s", start.elapsed().as_secs_f64());
}
