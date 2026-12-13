//! Randomness as a recorded tape of choices. A fresh run draws from a generator and records the draws; a replay reads
//! a (possibly edited) tape. Small values are the benign ones, so shrinking towards zero shrinks the scenario.

/// Every random decision of a run is one entry of a tape. A fresh run draws from a generator and records the draws; a replay reads a
/// (possibly edited) tape and draws fresh values only after its end. Editing the tape is how a failing run is shrunk.
#[derive(Clone)]
pub struct Tape {
    pub(crate) choices: Vec<u64>,
    pub(crate) pos: usize,
    state: u64,
    /// In a replay, a choice beyond the end of the tape is 0, the benign choice, instead of a fresh random value.
    zero_after_end: bool,
}

impl Tape {
    pub(crate) fn from_seed(seed: u64) -> Tape {
        Tape {
            choices: vec![],
            pos: 0,
            state: seed.wrapping_mul(0x9E3779B97F4A7C15) ^ 0xD1B54A32D192ED03,
            zero_after_end: false,
        }
    }
    pub fn replay(choices: Vec<u64>, seed: u64) -> Tape {
        Tape {
            choices,
            zero_after_end: true,
            ..Tape::from_seed(seed)
        }
    }
    fn fresh(&mut self) -> u64 {
        // splitmix64
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    /// A choice in `0..m`. Small values are the benign ones (no drop, shortest delay, first operation), so shrinking a tape towards zero
    /// shrinks a failing scenario towards the plainest one that still fails.
    pub(crate) fn next(&mut self, m: u64) -> u64 {
        let c = if self.pos < self.choices.len() {
            self.choices[self.pos]
        } else if self.zero_after_end {
            0
        } else {
            let c = self.fresh();
            self.choices.push(c);
            c
        };
        self.pos += 1;
        c % m.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_tape_records_its_draws_and_a_replay_reads_them_back() {
        let mut fresh = Tape::from_seed(42);
        let draws: Vec<u64> = (0..10).map(|_| fresh.next(1000)).collect();
        assert_eq!(fresh.choices.len(), 10);
        let mut replay = Tape::replay(fresh.choices.clone(), 42);
        assert_eq!(
            (0..10).map(|_| replay.next(1000)).collect::<Vec<_>>(),
            draws
        );
    }

    #[test]
    fn a_replay_reads_zero_after_the_end_of_its_tape() {
        let mut t = Tape::replay(vec![7], 1);
        assert_eq!((t.next(10), t.next(10), t.next(10)), (7, 0, 0));
        assert_eq!(t.choices, vec![7], "a replay records nothing new");
    }
}
