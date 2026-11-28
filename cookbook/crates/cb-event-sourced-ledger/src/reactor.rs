//! The reactor (a process manager) that finishes transfers. A transfer spans two accounts, which one append cannot
//! make atomic, so the reactor answers each `TransferredOut` with a `ReceiveTransfer` on the target, or sends the
//! money back when the target cannot take it.

use std::collections::BTreeSet;

use crate::domain::{CmdId, Command, Event};
use crate::ledger::{CmdError, Ledger, Outcome};
use crate::store::{EventStore, StoreError};
use crate::stored::{Stored, decode};
use crate::util::Rng;

/// Turns `TransferredOut` into `ReceiveTransfer` on the target. At-least-once: it may crash before saving its checkpoint
/// and re-process, or deliver twice. The command id is made from the log position of the event being answered, so every
/// repeat is a no-op and two transfers can never share an id, whatever numbers their senders chose.
#[derive(Default)]
pub(crate) struct Reactor {
    pub(crate) next_pos: u64,
    pub(crate) sent: u64,
    pub(crate) absorbed: u64,
    pub(crate) bounced: u64,
    /// transfers that could neither arrive nor go back: still in flight, for a person to look at
    stuck: BTreeSet<u64>,
    pub(crate) crash_pct: u64,
}

impl Reactor {
    /// A reactor that skips saving its checkpoint (as if it crashed first) `crash_pct` percent of the time.
    pub(crate) fn with_crash_pct(crash_pct: u64) -> Reactor {
        Reactor {
            crash_pct,
            ..Reactor::default()
        }
    }

    /// A store failure stops the tick before the checkpoint moves, so the same events are seen again.
    pub(crate) fn tick<S: EventStore>(
        &mut self,
        ledger: &mut Ledger<S>,
        rng: &mut Rng,
    ) -> Result<(), StoreError> {
        let fresh: Vec<Stored> = ledger.store.read_all(self.next_pos).to_vec();
        for s in &fresh {
            if let Event::TransferredOut {
                transfer,
                to,
                amount,
            } = decode(s)
            {
                let times = if rng.chance(25) { 2 } else { 1 }; // duplicate delivery
                for _ in 0..times {
                    self.deliver(ledger, s, transfer, &to, amount)?;
                }
            }
        }
        if !rng.chance(self.crash_pct) {
            self.next_pos += fresh.len() as u64; // "crash before checkpoint" = skip this line
        }
        Ok(())
    }

    fn deliver<S: EventStore>(
        &mut self,
        ledger: &mut Ledger<S>,
        s: &Stored,
        transfer: u64,
        to: &str,
        amount: i64,
    ) -> Result<(), StoreError> {
        // once the money has been sent back it must not arrive as well, even if the target can take it now
        let bounce = CmdId::Bounce(s.pos);
        if ledger.load(&s.stream).cmds.contains_key(&bounce) {
            self.absorbed += 1;
            return Ok(());
        }
        let receive = Command::ReceiveTransfer {
            transfer,
            from: s.stream.clone(),
            amount,
        };
        match ledger.execute(to, CmdId::Reaction(s.pos), &receive) {
            Ok(Outcome::Applied(_)) => self.sent += 1,
            Ok(Outcome::Duplicate) => self.absorbed += 1,
            Err(CmdError::Store(e)) => return Err(e),
            Err(CmdError::Domain(_)) => {
                let back = Command::ReceiveTransfer {
                    transfer,
                    from: to.to_owned(),
                    amount,
                };
                match ledger.execute(&s.stream, bounce, &back) {
                    Ok(_) => self.bounced += 1,
                    Err(CmdError::Store(e)) => return Err(e),
                    Err(CmdError::Domain(_)) => {
                        self.stuck.insert(s.pos);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    #[test]
    fn running_the_reactor_again_from_the_start_changes_nothing() {
        let mut l = Ledger::new(MemStore::default(), 0);
        for name in ["a", "b"] {
            l.execute(name, 1, &Command::Open).unwrap();
        }
        l.execute("a", 2, &Command::Deposit { amount: 9 }).unwrap();
        let send = Command::TransferOut {
            transfer: 1,
            to: "b".into(),
            amount: 9,
        };
        l.execute("a", 3, &send).unwrap();
        let mut r = Reactor::default();
        r.tick(&mut l, &mut Rng::new(1)).unwrap();
        let log = l.store.read_all(0).len();
        r.next_pos = 0; // lost its checkpoint
        r.tick(&mut l, &mut Rng::new(2)).unwrap();
        assert_eq!(
            l.store.read_all(0).len(),
            log,
            "the repeat appended nothing"
        );
        assert_eq!((l.load("a").balance, l.load("b").balance), (0, 9));
        assert!(r.absorbed >= 1);
    }
}
