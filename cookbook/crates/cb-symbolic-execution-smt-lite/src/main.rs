//! The demo: runs every check (the same ones `cargo test` runs) and the three demos, and prints what each one found.
//!   Run: cargo run --release -p cb-symbolic-execution-smt-lite

use symbolic_execution_smt_lite::checks;

fn main() {
    print!("{}", checks::test_solver_vs_brute_force());
    print!("{}", checks::test_suite());
    print!("{}", checks::test_random_programs());
    print!("{}", checks::demo_path_explosion());
    print!("{}", checks::demo_concolic_needle());
    print!("{}", checks::demo_loop_bound());
    println!("all symbolic execution checks passed");
}
