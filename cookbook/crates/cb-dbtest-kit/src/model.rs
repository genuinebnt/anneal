//! Model-based testing: run a random sequence of operations against the system under test and a simple model,
//! compare every answer, and shrink the sequence of the first mismatch.
use crate::{Rng, ddmin};
use std::fmt::Debug;

/// One operation of a workload. Generated from a seed, replayable, printable.
pub trait Op: Clone + Debug {
    fn generate(rng: &mut Rng, step: usize) -> Self;
}

#[derive(Debug)]
pub struct Failure<O> {
    pub seed: u64,
    pub original_len: usize,
    pub minimal: Vec<O>,
    pub message: String,
}

/// `run(ops)` builds a fresh system and model, applies the ops, and returns `Err(why)` on the first disagreement or
/// broken invariant. Try `seeds` seeds of `len` operations each; shrink the first failure.
pub fn run_model<O: Op>(
    seeds: std::ops::Range<u64>,
    len: usize,
    run: impl Fn(&[O]) -> Result<(), String>,
) -> Result<(), Failure<O>> {
    for seed in seeds {
        let mut rng = Rng::new(seed);
        let ops: Vec<O> = (0..len).map(|i| O::generate(&mut rng, i)).collect();
        if run(&ops).is_err() {
            let minimal = ddmin(&ops, |c| run(c).is_err());
            let message = run(&minimal).unwrap_err();
            return Err(Failure { seed, original_len: ops.len(), minimal, message });
        }
    }
    Ok(())
}
