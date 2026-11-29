//! The differential fuzz: every collector runs the same random mutator on three seeds, and the oracle checks it after
//! every collection. Then the two barriers are switched off, to show that the oracle catches what they prevent.

use crate::checks::mutator::drive;
use crate::{Generational, Heap, Incremental, collectors};

/// The seeds of the differential fuzz.
pub const FUZZ_SEEDS: [u64; 3] = [0x9E3779B97F4A7C15, 0xD1B54A32D192ED03, 0x2545F4914F6CDD1D];
/// Mutator operations per seed.
pub const FUZZ_OPS: usize = 30_000;

/// Runs the collector called `name` (see [`collectors`]) on every fuzz seed with the oracle on. Returns the number of
/// completed GC cycles and of oracle checks. Panics with the oracle's message on the first failure.
pub fn fuzz_collector(name: &str) -> (usize, usize) {
    let mut cycles = 0;
    let mut checks = 0;
    for seed in FUZZ_SEEDS {
        let mut heap = collectors().into_iter().find(|c| c.name() == name).unwrap();
        let r = drive(heap.as_mut(), seed, FUZZ_OPS, 16, true)
            .unwrap_or_else(|e| panic!("{name}: oracle failure: {e}"));
        cycles += r.cycles;
        checks += r.checks;
    }
    (cycles, checks)
}

/// Runs eight random mutators against a collector with its barrier switched off: the generational collector without
/// its remembered set (`generational == true`) or the incremental one without its insertion barrier. Returns the
/// collector's name and how many of the eight runs the oracle caught. Random schedules rarely hit the exact window the
/// scripted schedule forces, so several seeds are tried. Losing the remembered set must be caught at least once.
pub fn barrier_off_runs(generational: bool) -> (&'static str, usize) {
    let mut caught = 0;
    let mut name = "";
    for seed in 1..=8u64 {
        let mut heap: Box<dyn Heap> = if generational {
            Box::new(Generational::new(false))
        } else {
            Box::new(Incremental::new(false))
        };
        name = heap.name();
        caught +=
            drive(heap.as_mut(), seed * 0x9E3779B97F4A7C15, 30_000, 16, true).is_err() as usize;
    }
    if generational {
        assert!(caught > 0, "the remembered-set barrier is load-bearing");
    }
    (name, caught)
}
