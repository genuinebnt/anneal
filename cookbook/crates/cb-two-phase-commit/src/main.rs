//! The demo: runs every check in the order of the old single file. Each prints what it found, and a failed check
//! panics, so the binary exits with an error.

use two_phase_commit::checks::*;

fn main() {
    println!("== 2PC: cost of each flavour ==");
    cost_table();
    println!("\n== 2PC: crash at every step ==");
    crash_everywhere();
    println!("\n== 2PC: blocking and cooperative termination ==");
    blocking_demo();
    println!("\n== 2PC: random failure schedules ==");
    random_schedules();
    println!("\n== 3PC ==");
    three_pc_part();
}
