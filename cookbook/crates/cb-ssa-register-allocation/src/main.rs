//! The demo: shows one small program after every stage, then runs every check (the same ones `cargo test` runs) and
//! prints what they counted.   Run: cargo run --release -p cb-ssa-register-allocation

use ssa_register_allocation::checks::{
    random_programs, test_out_of_ssa_pitfalls, test_sequentialiser,
};
use ssa_register_allocation::demo::demo;

fn main() {
    print!("{}", demo());
    let cycles = test_sequentialiser();
    println!(
        "parallel-copy sequentialiser: 2000 random copy sets match parallel semantics ({cycles} cycles broken with a temp)"
    );
    let p = test_out_of_ssa_pitfalls();
    println!(
        "swap problem: parallel copy OK ({} cycle broken); naive in-order copies wrong on {}/6 inputs",
        p.swap_cycles_broken, p.swap_wrong
    );
    println!(
        "lost-copy problem: edge splitting OK ({} edge split); copies at block end wrong on {}/{} inputs",
        p.lost_copy_edges_split, p.lost_copy_wrong, p.lost_copy_inputs
    );

    let s = random_programs(300, 0x00C0_FFEE_1234_5678);
    let (programs, total) = (s.programs, &s.total);
    println!(
        "\n{programs} random structured programs x 5 inputs: AST == IR == SSA == optimised == phi-lowered == machine code (K=3..6, both allocators)"
    );
    println!(
        "  avg {} blocks/program, CHK converged in <= {} rounds, {} phis inserted, {} SSA defs",
        s.blocks / programs,
        s.max_rounds,
        total.phis,
        total.ssa_defs
    );
    println!(
        "  optimiser: {} -> {} insts; {:?}",
        total.insts_before, total.insts_after, total.opt
    );
    println!(
        "  out of SSA: {} critical edges split, {} copies, {} swap cycles broken",
        total.lower.edges_split, total.lower.copies, total.lower.cycles_broken
    );
    println!(
        "  K | spilled vars (colour / scan) | static insts (colour / scan) | ld+st (colour / scan) | moves coalesced (colour / scan)"
    );
    for k in 0..4 {
        println!(
            "  {} | {:>6} / {:<6}              | {:>6} / {:<6}              | {:>5} / {:<5}        | {:>5} / {:<5}",
            k + 3,
            total.spills[k][0],
            total.spills[k][1],
            total.code_size[k][0],
            total.code_size[k][1],
            total.mem_ops[k][0],
            total.mem_ops[k][1],
            total.elided[k][0],
            total.elided[k][1]
        );
    }
    println!("all assertions passed");
}
