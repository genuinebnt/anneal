//! The domain: events (facts), commands (requests) and the account aggregate.
//!
//! `decide(state, command)` is PURE: it looks at the state and returns the facts to record, or a
//! `DomainError`. `evolve(state, event)` is pure and TOTAL: an event already happened, so applying it never
//! fails. Everything else in the crate is plumbing around these two functions.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::util::fnv;

/// The CURRENT event shape (schema 2). Adjacently tagged so the stored JSON is `{"type": .., "data": {..}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub(crate) enum Event {
    Opened,
    Deposited {
        amount: i64,
    },
    Withdrawn {
        amount: i64,
        reason: String,
    },
    TransferredOut {
        transfer: u64,
        to: String,
        amount: i64,
    },
    TransferredIn {
        transfer: u64,
        from: String,
        amount: i64,
    },
    /// compensating event: `delta` is the balance change that cancels the effect of the event at version `target`
    Reversed {
        target: u64,
        delta: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) enum Command {
    Open,
    Deposit {
        amount: i64,
    },
    Withdraw {
        amount: i64,
        reason: String,
    },
    TransferOut {
        transfer: u64,
        to: String,
        amount: i64,
    },
    ReceiveTransfer {
        transfer: u64,
        from: String,
        amount: i64,
    },
    Reverse {
        target: u64,
    },
}

#[derive(Debug, Error, PartialEq, Clone)]
pub(crate) enum DomainError {
    #[error("account is not open")]
    NotOpen,
    #[error("account is already open")]
    AlreadyOpen,
    #[error("insufficient funds: have {have}, need {need}")]
    Insufficient { have: i64, need: i64 },
    #[error("amount must be positive")]
    NonPositive,
    #[error("event at version {0} cannot be reversed")]
    NotReversible(u64),
    #[error("event at version {0} was already reversed")]
    AlreadyReversed(u64),
    #[error("the balance would not fit")]
    Overflow,
    #[error("command id was already used for a different command")]
    IdReused,
}

/// Who made up a command id. The two kinds can never collide: a client cannot produce a `Reaction` id by choosing a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum CmdId {
    Client(u64),
    /// the answer to the event at this global log position
    Reaction(u64),
    /// the return of the money sent by the event at this position
    Bounce(u64),
}

impl From<u64> for CmdId {
    fn from(n: u64) -> CmdId {
        CmdId::Client(n)
    }
}

pub(crate) fn command_print(cmd: &Command) -> u64 {
    fnv(
        &serde_json::to_vec(cmd).expect("command serialises"),
        0xcbf2_9ce4_8422_2325,
    )
}

/// The aggregate state. `version` is the stream version it reflects; `cmds` powers idempotency; `deltas` remembers which
/// versions changed the balance (and by how much) so a later `Reverse` can be validated without reading history.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Account {
    pub(crate) version: u64,
    open: bool,
    pub(crate) balance: i64,
    /// command id -> fingerprint of the command it was used for
    pub(crate) cmds: BTreeMap<CmdId, u64>,
    deltas: BTreeMap<u64, i64>,
    reversed: BTreeSet<u64>,
}

fn positive(amount: i64) -> Result<i64, DomainError> {
    if amount > 0 {
        Ok(amount)
    } else {
        Err(DomainError::NonPositive)
    }
}

fn fits(a: &Account, delta: i64) -> Result<i64, DomainError> {
    a.balance.checked_add(delta).ok_or(DomainError::Overflow)
}

fn require_funds(a: &Account, need: i64) -> Result<(), DomainError> {
    if a.balance >= need {
        Ok(())
    } else {
        Err(DomainError::Insufficient {
            have: a.balance,
            need,
        })
    }
}

/// PURE: look at the state, decide which facts to record. No IO, no clock, so it is trivially testable.
pub(crate) fn decide(a: &Account, cmd: &Command) -> Result<Vec<Event>, DomainError> {
    if let Command::Open = cmd {
        return if a.open {
            Err(DomainError::AlreadyOpen)
        } else {
            Ok(vec![Event::Opened])
        };
    }
    if !a.open {
        return Err(DomainError::NotOpen);
    }
    let event = match cmd {
        Command::Open => unreachable!("handled above"),
        Command::Deposit { amount } => {
            fits(a, positive(*amount)?)?;
            Event::Deposited { amount: *amount }
        }
        Command::Withdraw { amount, reason } => {
            require_funds(a, positive(*amount)?)?;
            Event::Withdrawn {
                amount: *amount,
                reason: reason.clone(),
            }
        }
        Command::TransferOut {
            transfer,
            to,
            amount,
        } => {
            require_funds(a, positive(*amount)?)?;
            Event::TransferredOut {
                transfer: *transfer,
                to: to.clone(),
                amount: *amount,
            }
        }
        // no business rule can refuse money that already left the source. Only a missing account or an overflow can,
        // and then the reactor sends it back
        Command::ReceiveTransfer {
            transfer,
            from,
            amount,
        } => {
            fits(a, positive(*amount)?)?;
            Event::TransferredIn {
                transfer: *transfer,
                from: from.clone(),
                amount: *amount,
            }
        }
        Command::Reverse { target } => {
            let delta = *a
                .deltas
                .get(target)
                .ok_or(DomainError::NotReversible(*target))?;
            if a.reversed.contains(target) {
                return Err(DomainError::AlreadyReversed(*target));
            }
            require_funds(a, delta)?; // undoing a deposit must not overdraw
            // a stored event may hold any number, and the smallest one has no negative
            let back = delta.checked_neg().ok_or(DomainError::Overflow)?;
            fits(a, back)?;
            Event::Reversed {
                target: *target,
                delta: back,
            }
        }
    };
    Ok(vec![event])
}

/// PURE and TOTAL: applies a fact that already happened. Never validates (validation belongs to `decide`), and never
/// panics: facts from `decide` cannot overflow, and facts from anywhere else saturate.
pub(crate) fn evolve(mut a: Account, e: &Event) -> Account {
    a.version += 1;
    match e {
        Event::Opened => a.open = true,
        Event::Deposited { amount } => {
            a.balance = a.balance.saturating_add(*amount);
            a.deltas.insert(a.version, *amount);
        }
        Event::Withdrawn { amount, .. } => {
            a.balance = a.balance.saturating_sub(*amount);
            a.deltas.insert(a.version, amount.saturating_neg());
        }
        Event::TransferredOut { amount, .. } => a.balance = a.balance.saturating_sub(*amount),
        Event::TransferredIn { amount, .. } => a.balance = a.balance.saturating_add(*amount),
        Event::Reversed { target, delta } => {
            a.balance = a.balance.saturating_add(*delta);
            a.reversed.insert(*target);
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_with(balance: i64) -> Account {
        let a = evolve(Account::default(), &Event::Opened);
        evolve(a, &Event::Deposited { amount: balance })
    }

    #[test]
    fn decide_is_pure_and_records_nothing_when_it_refuses() {
        let a = open_with(10);
        let spend = Command::Withdraw {
            amount: 11,
            reason: "x".into(),
        };
        assert_eq!(
            decide(&a, &spend),
            Err(DomainError::Insufficient { have: 10, need: 11 })
        );
        assert_eq!(a, open_with(10), "the state is untouched");
        assert_eq!(
            decide(&a, &Command::Deposit { amount: 0 }),
            Err(DomainError::NonPositive)
        );
        assert_eq!(
            decide(&Account::default(), &Command::Deposit { amount: 5 }),
            Err(DomainError::NotOpen)
        );
    }

    #[test]
    fn evolve_remembers_what_a_reversal_needs() {
        let a = open_with(40);
        assert_eq!((a.version, a.balance), (2, 40));
        assert_eq!(
            a.deltas.get(&2),
            Some(&40),
            "version 2 changed the balance by 40"
        );
        let undo = decide(&a, &Command::Reverse { target: 2 }).unwrap();
        assert_eq!(
            undo,
            vec![Event::Reversed {
                target: 2,
                delta: -40
            }]
        );
        let a = evolve(a, &undo[0]);
        assert_eq!(a.balance, 0);
        assert_eq!(
            decide(&a, &Command::Reverse { target: 2 }),
            Err(DomainError::AlreadyReversed(2))
        );
    }

    #[test]
    fn a_command_fingerprint_tells_commands_apart() {
        let five = Command::Deposit { amount: 5 };
        assert_eq!(command_print(&five), command_print(&five.clone()));
        assert_ne!(
            command_print(&five),
            command_print(&Command::Deposit { amount: 6 })
        );
    }
}
