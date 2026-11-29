//! The binary: part 1 (single-decree Paxos), then part 2 (Multi-Paxos), with the old file's headings. A failed check
//! panics, so the binary exits with an error.

use paxos_basic_and_multi::checks;

fn main() {
    println!("== PART 1: single-decree Paxos ==");
    checks::single_chaos();
    checks::amnesia_is_caught();

    println!("-- dueling proposers");
    checks::scripted_livelock();
    checks::contention_stats();

    println!("\n== PART 2: Multi-Paxos ==");
    checks::multi_scripted();
    checks::multi_chaos();
}
