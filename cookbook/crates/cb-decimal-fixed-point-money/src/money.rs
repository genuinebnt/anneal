//! `Currency` (a code and its minor-unit digits), `Money` (an `i64` of minor units) and `allocate`, which splits an
//! amount by weights so the shares add up exactly.

use crate::decimal::Decimal;
use crate::rounding::{MoneyError, Res, Round};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Currency {
    pub(crate) code: &'static str,
    pub(crate) exp: u32, // digits after the decimal point in the minor unit
}

pub const USD: Currency = Currency {
    code: "USD",
    exp: 2,
};
pub const EUR: Currency = Currency {
    code: "EUR",
    exp: 2,
};
pub const JPY: Currency = Currency {
    code: "JPY",
    exp: 0,
};
pub const KWD: Currency = Currency {
    code: "KWD",
    exp: 3,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Money {
    pub(crate) minor: i64,
    pub(crate) cur: Currency,
}

impl Money {
    pub fn new(minor: i64, cur: Currency) -> Money {
        Money { minor, cur }
    }
    pub fn as_decimal(self) -> Decimal {
        Decimal::new(self.minor as i128, self.cur.exp)
    }
    pub fn from_decimal(d: Decimal, cur: Currency, mode: Round) -> Res<Money> {
        let r = d.rescale(cur.exp, mode)?;
        Ok(Money::new(
            i64::try_from(r.coef).map_err(|_| MoneyError::Overflow)?,
            cur,
        ))
    }
    fn same(self, o: Money) -> Res<()> {
        if self.cur == o.cur {
            Ok(())
        } else {
            Err(MoneyError::CurrencyMismatch(self.cur.code, o.cur.code))
        }
    }
    pub fn checked_add(self, o: Money) -> Res<Money> {
        self.same(o)?;
        Ok(Money::new(
            self.minor
                .checked_add(o.minor)
                .ok_or(MoneyError::Overflow)?,
            self.cur,
        ))
    }
    pub fn checked_sub(self, o: Money) -> Res<Money> {
        self.same(o)?;
        Ok(Money::new(
            self.minor
                .checked_sub(o.minor)
                .ok_or(MoneyError::Overflow)?,
            self.cur,
        ))
    }
    pub fn checked_mul_int(self, k: i64) -> Res<Money> {
        Ok(Money::new(
            self.minor.checked_mul(k).ok_or(MoneyError::Overflow)?,
            self.cur,
        ))
    }
    /// multiply by a rate (tax, interest) and round ONCE, back to minor units
    pub fn apply_rate(self, rate: Decimal, mode: Round) -> Res<Money> {
        Money::from_decimal(self.as_decimal().checked_mul(rate)?, self.cur, mode)
    }
    /// convert with an exchange rate (units of `to` per unit of self's currency)
    pub fn convert(self, rate: Decimal, to: Currency, mode: Round) -> Res<Money> {
        Money::from_decimal(self.as_decimal().checked_mul(rate)?, to, mode)
    }
}

/// Largest remainder allocation: shares are proportional to weights and sum EXACTLY to `total`.
pub fn allocate(total: i64, weights: &[u64]) -> Res<Vec<i64>> {
    let w_sum: u128 = weights.iter().map(|&w| w as u128).sum();
    if w_sum == 0 {
        return Err(MoneyError::NoWeights);
    }
    let t = total.unsigned_abs() as u128;
    let mut floors = Vec::with_capacity(weights.len());
    let mut rems = Vec::with_capacity(weights.len());
    for &w in weights {
        let prod = t.checked_mul(w as u128).ok_or(MoneyError::Overflow)?;
        floors.push(prod / w_sum);
        rems.push(prod % w_sum);
    }
    let mut leftover = t - floors.iter().sum::<u128>(); // always < number of shares with a non-zero remainder
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| rems[b].cmp(&rems[a]).then(a.cmp(&b))); // biggest remainder first, lower index on ties
    for &i in &order {
        if leftover == 0 {
            break;
        }
        floors[i] += 1;
        leftover -= 1;
    }
    let sign = if total < 0 { -1i128 } else { 1 };
    Ok(floors
        .into_iter()
        .map(|f| (sign * f as i128) as i64)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_shares_always_add_up_to_the_total() {
        let shares = allocate(-1001, &[1, 2, 3]).unwrap();
        assert_eq!(shares.iter().sum::<i64>(), -1001);
        assert_eq!(shares, vec![-167, -334, -500]);
    }

    #[test]
    fn a_rate_is_applied_with_one_rounding_back_to_minor_units() {
        // 10.00 USD at 0.5% = 5 cents exactly; 0.15 USD at 0.5% = 0.075 cents, which rounds to 0
        let rate = Decimal::parse("0.005").unwrap();
        assert_eq!(
            Money::new(1000, USD).apply_rate(rate, Round::HalfUp),
            Ok(Money::new(5, USD))
        );
        assert_eq!(
            Money::new(15, USD).apply_rate(rate, Round::HalfUp),
            Ok(Money::new(0, USD))
        );
    }

    #[test]
    fn a_currency_mismatch_is_an_error_not_a_sum() {
        assert_eq!(
            Money::new(1, JPY).checked_sub(Money::new(1, USD)),
            Err(MoneyError::CurrencyMismatch("JPY", "USD"))
        );
    }
}
