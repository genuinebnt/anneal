//! A double-entry ledger: every entry's postings sum to zero, and a failed entry changes nothing.

use std::collections::BTreeMap;

use crate::rounding::{MoneyError, Res};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledger {
    pub(crate) balances: BTreeMap<String, i64>,
    entries: u64,
}

impl Ledger {
    /// Post one entry atomically. Postings must sum to zero (debits positive, credits negative, or vice versa).
    pub fn post(&mut self, postings: &[(&str, i64)]) -> Res<()> {
        let sum: i128 = postings.iter().map(|p| p.1 as i128).sum();
        if sum != 0 {
            return Err(MoneyError::Unbalanced { sum });
        }
        let mut staged: BTreeMap<String, i64> = BTreeMap::new();
        for &(acct, amt) in postings {
            let cur = staged
                .get(acct)
                .or(self.balances.get(acct))
                .copied()
                .unwrap_or(0);
            staged.insert(
                acct.to_string(),
                cur.checked_add(amt).ok_or(MoneyError::Overflow)?,
            );
        }
        self.balances.extend(staged); // commit only after every posting succeeded
        self.entries += 1;
        Ok(())
    }
    pub fn total(&self) -> i128 {
        self.balances.values().map(|&v| v as i128).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unbalanced_entry_is_refused_and_changes_nothing() {
        let mut ledger = Ledger::default();
        ledger.post(&[("cash", 500), ("revenue", -500)]).unwrap();
        let before = ledger.clone();
        assert_eq!(
            ledger.post(&[("cash", 10), ("revenue", -9)]),
            Err(MoneyError::Unbalanced { sum: 1 })
        );
        assert_eq!(ledger, before);
    }

    #[test]
    fn the_same_account_twice_in_one_entry_adds_both_postings() {
        let mut ledger = Ledger::default();
        ledger
            .post(&[("cash", 5), ("cash", 5), ("revenue", -10)])
            .unwrap();
        assert_eq!(ledger.balances["cash"], 10);
        assert_eq!(ledger.total(), 0);
    }
}
