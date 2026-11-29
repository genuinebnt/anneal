//! The binary: the six checks of the old `main`, in order. A failed check panics, so the binary exits with an error.

use abd_register_simulation::checks;

fn main() {
    // 0. a tape that picks the worst loss and copy rates, then runs out, injects neither: every draw after its end is 0
    checks::zero_means_no_fault();
    // 1. one seed gives one run
    checks::one_seed_one_run();
    // 2. unless a HashMap decides the order of the resends
    checks::hash_order_breaks_replay();
    // 3. the correct register: every verdict is a real "yes", and the faults really happen
    checks::correct_register_is_linearizable();
    // 4. regression: each of these seeds made a writer reuse a timestamp
    checks::regression_seeds_stay_linearizable();
    // 5. each planted bug is found, replays, and shrinks
    checks::planted_bugs_are_found_and_shrunk();
}
