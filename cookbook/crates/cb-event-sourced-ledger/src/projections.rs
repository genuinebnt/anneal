//! The query side (CQRS): read models built from the global log with a checkpoint. They are disposable:
//! rebuilding from position 0 must give exactly the model that was kept up to date step by step.

use std::collections::BTreeMap;

use crate::domain::Event;
use crate::store::EventStore;
use crate::stored::{Stored, decode};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Day {
    pub(crate) deposited: i128,
    withdrawn: i128,
    transferred: i128,
    /// net balance change of the reversals made on this day, whatever day they correct
    pub(crate) reversed: i128,
    events: u64,
}

/// Three read models in one struct, sharing one checkpoint (`next_pos`). Everything is derived: delete it and rebuild.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct ReadModels {
    pub(crate) next_pos: u64,
    pub(crate) balances: BTreeMap<String, i64>,
    pub(crate) daily: BTreeMap<u64, Day>,
    spent: BTreeMap<String, i128>,
}

impl ReadModels {
    pub(crate) fn apply(&mut self, s: &Stored) {
        let day = self.daily.entry(s.ts / 86_400).or_default();
        day.events += 1;
        let bal = self.balances.entry(s.stream.clone()).or_insert(0);
        let spent = self.spent.entry(s.stream.clone()).or_insert(0);
        let wide = i128::from;
        match decode(s) {
            Event::Opened => {}
            Event::Deposited { amount } => {
                *bal = bal.saturating_add(amount);
                day.deposited += wide(amount);
            }
            Event::Withdrawn { amount, .. } => {
                *bal = bal.saturating_sub(amount);
                *spent += wide(amount);
                day.withdrawn += wide(amount);
            }
            Event::TransferredOut { amount, .. } => {
                *bal = bal.saturating_sub(amount);
                *spent += wide(amount);
                day.transferred += wide(amount);
            }
            Event::TransferredIn { amount, .. } => *bal = bal.saturating_add(amount),
            Event::Reversed { delta, .. } => {
                *bal = bal.saturating_add(delta);
                // an earlier day's totals are history: the correction is counted on its own day, in its own column
                day.reversed += wide(delta);
                if delta > 0 {
                    *spent -= wide(delta); // a withdrawal that was undone was not spent
                }
            }
        }
    }

    /// subscribe: process everything after the checkpoint, then advance it (at-least-once safe because apply is only
    /// ever followed by the checkpoint bump in the same in-memory step; a durable model would store both atomically)
    pub(crate) fn catch_up<S: EventStore>(&mut self, store: &S) {
        for s in store.read_all(self.next_pos) {
            self.apply(s);
            self.next_pos = s.pos + 1;
        }
    }

    pub(crate) fn rebuild<S: EventStore>(store: &S) -> ReadModels {
        let mut rm = ReadModels::default();
        rm.catch_up(store);
        rm
    }

    /// time travel on the read side: the model as of global position `pos` (exclusive)
    pub(crate) fn as_of<S: EventStore>(store: &S, pos: u64) -> ReadModels {
        let mut rm = ReadModels::default();
        for s in store.read_all(0).iter().take_while(|s| s.pos < pos) {
            rm.apply(s);
            rm.next_pos = s.pos + 1;
        }
        rm
    }

    pub(crate) fn top_spenders(&self, n: usize) -> Vec<(String, i128)> {
        let mut v: Vec<(String, i128)> = self.spent.iter().map(|(k, v)| (k.clone(), *v)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Command;
    use crate::ledger::Ledger;
    use crate::store::MemStore;

    #[test]
    fn catching_up_in_steps_equals_a_rebuild() {
        let mut l = Ledger::new(MemStore::default(), 0);
        l.execute("a", 1, &Command::Open).unwrap();
        l.execute("a", 2, &Command::Deposit { amount: 50 }).unwrap();
        let mut rm = ReadModels::default();
        rm.catch_up(&l.store);
        let spend = Command::Withdraw {
            amount: 20,
            reason: "food".into(),
        };
        l.execute("a", 3, &spend).unwrap();
        rm.catch_up(&l.store);
        assert_eq!(rm, ReadModels::rebuild(&l.store));
        assert_eq!((rm.next_pos, rm.balances["a"]), (3, 30));
        assert_eq!(rm.top_spenders(5), vec![("a".to_owned(), 20)]);
    }
}
