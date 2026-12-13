//! A linearizability checker (Wing and Gong's search with Lowe's memo of visited states). It knows nothing about
//! replicas: give it a sequential model and a history, and it looks for one order that explains every result.

use std::collections::HashSet;
use std::hash::Hash;

/// A sequential specification: how the object behaves when operations are applied one at a time.
pub trait Model {
    type State: Clone + Eq + Hash;
    type Input: Clone;
    type Output: Clone + PartialEq;
    fn init(&self) -> Self::State;
    /// Apply `input`. `output` is what the client saw, or `None` when the operation never returned. Returns the next state, or `None`
    /// if the object could not have produced that output in this state.
    fn step(
        &self,
        state: &Self::State,
        input: &Self::Input,
        output: Option<&Self::Output>,
    ) -> Option<Self::State>;
}

#[derive(Clone, Debug)]
pub struct Op<I, O> {
    pub client: usize,
    pub input: I,
    /// `None` when the operation never returned.
    pub output: Option<O>,
    /// Logical or physical times; only their order matters. `call < ret`.
    pub call: u64,
    pub ret: u64,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Verdict {
    Linearizable,
    NotLinearizable,
    /// The search was stopped after `limit` steps without an answer.
    Unknown,
}

/// Check one history. `limit` bounds the number of search steps (the problem is NP-complete).
pub fn check<M: Model>(model: &M, history: &[Op<M::Input, M::Output>], limit: u64) -> Verdict {
    let n = history.len();
    let words = n.div_ceil(64).max(1);
    let completed: Vec<usize> = (0..n).filter(|&i| history[i].output.is_some()).collect();
    let mut cache: HashSet<(Vec<u64>, M::State)> = HashSet::new();
    let mut steps = 0u64;
    let mut done = vec![0u64; words];
    let initial = model.init();
    match search(
        model, history, &completed, &mut done, &initial, &mut cache, &mut steps, limit,
    ) {
        Some(true) => Verdict::Linearizable,
        Some(false) => Verdict::NotLinearizable,
        None => Verdict::Unknown,
    }
}

fn bit(v: &[u64], i: usize) -> bool {
    v[i / 64] >> (i % 64) & 1 == 1
}

#[allow(clippy::too_many_arguments)]
fn search<M: Model>(
    model: &M,
    h: &[Op<M::Input, M::Output>],
    completed: &[usize],
    done: &mut Vec<u64>,
    state: &M::State,
    cache: &mut HashSet<(Vec<u64>, M::State)>,
    steps: &mut u64,
    limit: u64,
) -> Option<bool> {
    // success: every operation that returned has been placed in the order (pending ones may be left out)
    if completed.iter().all(|&i| bit(done, i)) {
        return Some(true);
    }
    if *steps >= limit {
        return None;
    }
    *steps += 1;
    if cache.contains(&(done.clone(), state.clone())) {
        return Some(false);
    }
    // an operation can go next if no unplaced operation had already returned before it was called
    let first_return = (0..h.len())
        .filter(|&i| !bit(done, i) && h[i].output.is_some())
        .map(|i| h[i].ret)
        .min()
        .unwrap();
    for i in 0..h.len() {
        if bit(done, i) || h[i].call > first_return {
            continue;
        }
        if let Some(next) = model.step(state, &h[i].input, h[i].output.as_ref()) {
            done[i / 64] |= 1 << (i % 64);
            let r = search(model, h, completed, done, &next, cache, steps, limit);
            done[i / 64] &= !(1 << (i % 64));
            match r {
                Some(true) => return Some(true),
                None => return None,
                Some(false) => {}
            }
        }
    }
    cache.insert((done.clone(), state.clone()));
    Some(false)
}

// ---- the model -----------------------------------------------------------------

/// A single read/write register, initially 0.
pub struct Register;

#[derive(Clone, Debug, PartialEq)]
pub enum RegIn {
    Write(i64),
    Read,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RegOut {
    Ack,
    Value(i64),
}

impl Model for Register {
    type State = i64;
    type Input = RegIn;
    type Output = RegOut;
    fn init(&self) -> i64 {
        0
    }
    fn step(&self, s: &i64, input: &RegIn, output: Option<&RegOut>) -> Option<i64> {
        match (input, output) {
            (RegIn::Write(v), None | Some(RegOut::Ack)) => Some(*v),
            (RegIn::Read, None) => Some(*s),
            (RegIn::Read, Some(RegOut::Value(v))) if v == s => Some(*s),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(
        client: usize,
        input: RegIn,
        output: Option<RegOut>,
        call: u64,
        ret: u64,
    ) -> Op<RegIn, RegOut> {
        Op {
            client,
            input,
            output,
            call,
            ret,
        }
    }

    #[test]
    fn a_read_that_starts_after_a_write_returned_must_see_it() {
        let w = op(0, RegIn::Write(5), Some(RegOut::Ack), 1, 2);
        let fresh = op(1, RegIn::Read, Some(RegOut::Value(5)), 3, 4);
        let stale = op(1, RegIn::Read, Some(RegOut::Value(0)), 3, 4);
        assert_eq!(
            check(&Register, &[w.clone(), fresh], 1000),
            Verdict::Linearizable
        );
        assert_eq!(
            check(&Register, &[w, stale], 1000),
            Verdict::NotLinearizable
        );
    }

    #[test]
    fn an_overlapping_read_may_see_the_old_or_the_new_value() {
        let w = op(0, RegIn::Write(5), Some(RegOut::Ack), 1, 4);
        for seen in [0, 5] {
            let r = op(1, RegIn::Read, Some(RegOut::Value(seen)), 2, 3);
            assert_eq!(
                check(&Register, &[w.clone(), r], 1000),
                Verdict::Linearizable
            );
        }
    }

    #[test]
    fn a_write_that_never_returned_may_be_left_out() {
        let w = op(0, RegIn::Write(5), None, 1, u64::MAX);
        let r = op(1, RegIn::Read, Some(RegOut::Value(0)), 2, 3);
        assert_eq!(check(&Register, &[w, r], 1000), Verdict::Linearizable);
    }

    #[test]
    fn the_step_limit_gives_unknown_not_a_wrong_answer() {
        let w = op(0, RegIn::Write(5), Some(RegOut::Ack), 1, 2);
        assert_eq!(check(&Register, &[w], 0), Verdict::Unknown);
    }
}
