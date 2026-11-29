//! The transactional sink: it applies panes (overwrite or add), retractions, late records and joined pairs, and
//! commits each epoch at most once, so a commit sent again after a crash has no second effect.

use std::collections::BTreeMap;

use crate::model::{Accumulation, Agg, Out, WinKey};

#[derive(Default)]
pub(crate) struct Sink {
    pub(crate) table: BTreeMap<WinKey, Agg>,
    pub(crate) late: Vec<u32>,
    pub(crate) joined: Vec<(u32, u32)>,
    pub(crate) panes: Vec<Out>, // every applied pane, for trigger statistics and checks
    last_epoch: u64,
}
impl Sink {
    pub(crate) fn apply(&mut self, o: &Out) {
        match o {
            Out::Pane { win, agg, mode, .. } => {
                match mode {
                    Accumulation::Accumulating => {
                        self.table.insert(*win, *agg);
                    }
                    Accumulation::Discarding => {
                        self.table.entry(*win).or_insert(Agg::EMPTY).merge(agg)
                    }
                }
                self.panes.push(o.clone());
            }
            Out::Retract { win } => {
                self.table.remove(win);
            }
            Out::LateRecord { id } => self.late.push(*id),
            Out::Joined { a, b } => self.joined.push((*a, *b)),
        }
    }
    /// Phase two of the two-phase commit. Idempotent by epoch number.
    pub(crate) fn commit(&mut self, epoch: u64, outs: &[Out]) -> bool {
        if epoch <= self.last_epoch {
            return false;
        }
        outs.iter().for_each(|o| self.apply(o));
        self.last_epoch = epoch;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Timing;

    fn pane(count: u64, mode: Accumulation) -> Out {
        let mut agg = Agg::EMPTY;
        (0..count).for_each(|_| agg.add(1));
        Out::Pane {
            win: (1, 0, 10),
            agg,
            timing: Timing::Early,
            mode,
            fired_at: 0,
        }
    }

    #[test]
    fn accumulating_panes_overwrite_and_discarding_panes_add() {
        let mut acc = Sink::default();
        acc.apply(&pane(2, Accumulation::Accumulating));
        acc.apply(&pane(3, Accumulation::Accumulating));
        assert_eq!(acc.table[&(1, 0, 10)].count, 3);
        let mut dis = Sink::default();
        dis.apply(&pane(2, Accumulation::Discarding));
        dis.apply(&pane(3, Accumulation::Discarding));
        assert_eq!(dis.table[&(1, 0, 10)].count, 5);
    }

    #[test]
    fn an_epoch_is_applied_once_and_older_epochs_are_ignored() {
        let mut s = Sink::default();
        let outs = [pane(1, Accumulation::Discarding)];
        assert!(s.commit(1, &outs));
        assert!(!s.commit(1, &outs), "the commit sent again after a crash");
        assert!(s.commit(2, &outs));
        assert!(!s.commit(1, &outs), "an older epoch");
        assert_eq!(s.table[&(1, 0, 10)].count, 2);
    }
}
