//! The binary: the annotated timeline, then the 500 chaos schedules, then the teeth check, with the old file's headings.
//! A failed check panics, so the binary exits with an error.

use raft_consensus::checks;

fn main() {
    println!("== annotated timeline (calm network, seed 11) ==");
    checks::annotated_timeline();

    println!(
        "\n== 500 random chaos schedules: crashes, partitions, 10% loss, 5% duplication, stragglers; invariants after EVERY event =="
    );
    checks::chaos_schedules();

    println!(
        "\n== teeth: the same schedules with a voter that skips the 'candidate log up to date' check =="
    );
    checks::broken_voter_is_caught();
}
