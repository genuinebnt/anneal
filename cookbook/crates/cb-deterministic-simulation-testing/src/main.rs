//! The binary: the four checks of the old `main`, in order. A failed check panics, so the binary exits with an error.

use deterministic_simulation_testing::checks;

fn main() {
    // 1. determinism: same seed, same plan, byte-identical trace
    checks::determinism();
    // 2. the correct system survives 2000 seeds of faults
    checks::correct_system_survives();
    // 2b. every call and reply in the history has its own event number
    checks::history_stamps_are_unique();
    // 3. the injected bugs are found, replayed and shrunk
    checks::injected_bugs_are_found_replayed_and_shrunk();
}
