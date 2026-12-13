//! The report: every check in the old order, each printing what it found.
//! Run: cargo run --release -p cb-loop-optimizations

use loop_optimizations::checks;

fn main() {
    print!("{}", checks::verify_dominators());
    print!("{}", checks::demo_licm_shapes());
    print!("{}", checks::demo_conditional_check());
    print!("{}", checks::demo_strength());
    print!("{}", checks::verify_passes());
    print!("{}", checks::verify_nests());
    println!("loop_optimizations: all checks passed");
}
