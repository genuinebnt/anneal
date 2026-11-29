//! The typed error every operation returns, the five rounding modes, and `div_round`: the one place rounding logic
//! lives. Everything else that rounds calls it.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoneyError {
    Overflow,
    DivisionByZero,
    CurrencyMismatch(&'static str, &'static str),
    Parse(String),
    Unbalanced { sum: i128 },
    NoWeights,
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MoneyError::Overflow => write!(f, "arithmetic overflow"),
            MoneyError::DivisionByZero => write!(f, "division by zero"),
            MoneyError::CurrencyMismatch(a, b) => write!(f, "currency mismatch: {a} vs {b}"),
            MoneyError::Parse(s) => write!(f, "cannot parse money: {s}"),
            MoneyError::Unbalanced { sum } => write!(f, "entry does not balance (sum {sum})"),
            MoneyError::NoWeights => write!(f, "all weights are zero"),
        }
    }
}

impl std::error::Error for MoneyError {}
pub(crate) type Res<T> = Result<T, MoneyError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    HalfUp,   // ties away from zero (what most people learn in school; biased upward in magnitude)
    HalfEven, // ties to the even neighbour (banker's rounding; unbiased over many ties)
    Floor,    // toward -infinity
    Ceil,     // toward +infinity
    TowardZero,
}

pub const ROUNDS: [Round; 5] = [
    Round::HalfUp,
    Round::HalfEven,
    Round::Floor,
    Round::Ceil,
    Round::TowardZero,
];

pub(crate) fn pow10(k: u32) -> Res<i128> {
    10i128.checked_pow(k).ok_or(MoneyError::Overflow)
}

/// n / d rounded to an integer by `mode`. The one place rounding logic lives.
pub(crate) fn div_round(n: i128, d: i128, mode: Round) -> Res<i128> {
    if d == 0 {
        return Err(MoneyError::DivisionByZero);
    }
    let (n, d) = if d < 0 {
        (n.checked_neg().ok_or(MoneyError::Overflow)?, -d)
    } else {
        (n, d)
    };
    let q = n.div_euclid(d); // floor, because d > 0
    let r = n.rem_euclid(d); // 0 <= r < d, value = q + r/d
    if r == 0 {
        return Ok(q);
    }
    let twice = r * 2; // compare the fraction with one half without any division
    let up = match mode {
        Round::Floor => false,
        Round::Ceil => true,
        Round::TowardZero => n < 0, // for negatives floor goes away from zero, so step back up
        Round::HalfUp => twice > d || (twice == d && n > 0), // tie: away from zero = up when positive
        Round::HalfEven => twice > d || (twice == d && q.rem_euclid(2) == 1),
    };
    q.checked_add(up as i128).ok_or(MoneyError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_even_sends_ties_to_the_even_neighbour_and_half_up_away_from_zero() {
        // 2.5, 3.5 and -2.5 as n / 2
        assert_eq!(div_round(5, 2, Round::HalfEven), Ok(2));
        assert_eq!(div_round(7, 2, Round::HalfEven), Ok(4));
        assert_eq!(div_round(-5, 2, Round::HalfUp), Ok(-3));
        assert_eq!(div_round(-5, 2, Round::TowardZero), Ok(-2));
    }

    #[test]
    fn a_negative_divisor_rounds_the_true_quotient() {
        // 7 / -2 = -3.5
        assert_eq!(div_round(7, -2, Round::Floor), Ok(-4));
        assert_eq!(div_round(7, -2, Round::Ceil), Ok(-3));
    }
}
