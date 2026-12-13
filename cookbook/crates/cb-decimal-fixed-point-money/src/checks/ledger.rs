//! 3000 random ledger operations with injected unbalanced and overflowing entries: the total stays zero.

use crate::checks::Rng;
use crate::ledger::Ledger;
use crate::money::allocate;
use crate::rounding::MoneyError;

pub fn check_ledger(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let mut ledger = Ledger::default();
    let accounts = [
        "cash",
        "revenue",
        "fees",
        "tax",
        "partner_a",
        "partner_b",
        "customer",
    ];
    let (mut ok, mut rejected_unbalanced, mut rejected_overflow) = (0, 0, 0);
    for step in 0..3000 {
        let before = ledger.clone();
        match rng.next() % 6 {
            0 | 1 => {
                // customer pays; fee split between three accounts by weights
                let amount = rng.range(1, 1_000_000);
                let weights = [rng.next() % 10, rng.next() % 10, 1 + rng.next() % 10];
                let shares = allocate(amount, &weights).unwrap();
                let postings = vec![
                    ("customer", amount),
                    ("fees", -shares[0]),
                    ("tax", -shares[1]),
                    ("revenue", -shares[2]),
                ];
                ledger.post(&postings).unwrap();
                ok += 1;
            }
            2 => {
                let amount = rng.range(-5000, 5000);
                ledger
                    .post(&[
                        (accounts[(rng.next() % 7) as usize], amount),
                        ("cash", -amount),
                    ])
                    .unwrap();
                ok += 1;
            }
            3 => {
                // failure injection: off-by-one-cent entry must be rejected and change nothing
                let amount = rng.range(1, 10_000);
                let err = ledger
                    .post(&[("cash", amount), ("revenue", -amount + 1)])
                    .unwrap_err();
                assert_eq!(err, MoneyError::Unbalanced { sum: 1 });
                assert_eq!(ledger, before, "rejected entry changed the ledger");
                rejected_unbalanced += 1;
            }
            4 => {
                // overflow injection: balanced entry whose second posting overflows must be atomic
                ledger
                    .post(&[("big", i64::MAX - 5), ("cash", -(i64::MAX - 5))])
                    .ok();
                let b = ledger.clone();
                let r = ledger.post(&[("cash", 3), ("big", 10), ("revenue", -13)]);
                if r == Err(MoneyError::Overflow) {
                    assert_eq!(ledger, b, "failed entry must leave the ledger untouched");
                    rejected_overflow += 1;
                }
                ledger
                    .post(&[
                        ("big", -(ledger.balances["big"])),
                        ("cash", ledger.balances["big"]),
                    ])
                    .unwrap();
            }
            _ => {
                let parts = allocate(rng.range(1, 100_000), &[3, 2, 1, 1]).unwrap();
                let total: i64 = parts.iter().sum();
                ledger
                    .post(&[
                        ("customer", total),
                        ("partner_a", -parts[0]),
                        ("partner_b", -parts[1]),
                        ("tax", -parts[2] - parts[3]),
                    ])
                    .unwrap();
                ok += 1;
            }
        }
        assert_eq!(
            ledger.total(),
            0,
            "sum of all balances is zero at step {step}"
        );
    }
    out.push(format!(
        "ledger: 3000 random operations: {ok} posted, {rejected_unbalanced} unbalanced entries rejected, {rejected_overflow} overflows rejected atomically; sum of balances always 0"
    ));
    assert!(rejected_unbalanced > 100 && rejected_overflow > 10);
    out
}
