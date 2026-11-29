//! The shrinker. It edits the tape of a failing run and keeps every edit after which the run still fails.

use crate::config::Config;
use crate::run::run;
use crate::sim::Run;
use crate::tape::Tape;

/// Shrink the tape of a failing run: try deleting stretches of choices and zeroing them (zero is the benign choice everywhere), keeping any
/// change after which the run still fails. Returns the smallest failing tape found, its run, and the number of replays tried.
pub(crate) fn shrink(cfg: &Config, seed: u64, failing: &Run, max_replays: usize) -> (Run, usize) {
    let tried_cell = std::cell::Cell::new(0usize);
    let fails = |choices: &Vec<u64>| -> Option<Run> {
        tried_cell.set(tried_cell.get() + 1);
        if tried_cell.get() > max_replays {
            return None;
        }
        let r = run(cfg, Tape::replay(choices.clone(), seed));
        crate::run::fails(&r).then_some(r)
    };
    let mut best = failing.tape.clone();
    let mut best_run = run(cfg, Tape::replay(best.clone(), seed));
    let mut progress = true;
    while progress {
        progress = false;
        // delete stretches, longest first
        let mut chunk = best.len().max(1) / 2;
        while chunk >= 1 {
            let mut i = 0;
            while i + chunk <= best.len() {
                let mut cand = best.clone();
                cand.drain(i..i + chunk);
                if let Some(r) = fails(&cand) {
                    best = cand;
                    best_run = r;
                    progress = true;
                } else {
                    i += chunk;
                }
            }
            chunk /= 2;
        }
        // zero stretches
        let mut chunk = best.len().max(1) / 2;
        while chunk >= 1 {
            let mut i = 0;
            while i + chunk <= best.len() {
                if best[i..i + chunk].iter().any(|&c| c != 0) {
                    let mut cand = best.clone();
                    cand[i..i + chunk].iter_mut().for_each(|c| *c = 0);
                    if let Some(r) = fails(&cand) {
                        best = cand;
                        best_run = r;
                        progress = true;
                    }
                }
                i += chunk;
            }
            chunk /= 2;
        }
        // lower single choices: to zero, then by halves and by one
        for i in 0..best.len() {
            for lower in [0, best[i] / 2, best[i].saturating_sub(1)] {
                if lower < best[i] {
                    let mut cand = best.clone();
                    cand[i] = lower;
                    if let Some(r) = fails(&cand) {
                        best = cand;
                        best_run = r;
                        progress = true;
                        break;
                    }
                }
            }
        }
    }
    best_run.tape = best;
    (best_run, tried_cell.get().min(max_replays))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Bugs;
    use crate::run::{fails, run_seed};

    #[test]
    fn a_shrunk_tape_still_fails_and_the_replay_budget_holds() {
        let cfg = Config {
            bugs: Bugs::only(6),
            ..Config::default()
        }; // early_write_ack fails at seed 0
        let first = run_seed(&cfg, 0);
        assert!(fails(&first));
        let (small, tried) = shrink(&cfg, 0, &first, 2000);
        assert!(fails(&small) && tried <= 2000);
        assert!(small.history.len() <= first.history.len());
    }
}
