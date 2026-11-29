//! `Decimal`: decimal fixed point, value = coef / 10^scale. Add, subtract and multiply are exact and checked; division
//! and rescaling take an explicit scale and rounding mode.

use std::fmt;

use crate::rounding::{MoneyError, Res, Round, div_round, pow10};

#[derive(Clone, Copy, Debug)]
pub struct Decimal {
    pub(crate) coef: i128,
    pub(crate) scale: u32,
}

impl Decimal {
    pub fn new(coef: i128, scale: u32) -> Decimal {
        Decimal { coef, scale }
    }
    pub fn parse(s: &str) -> Res<Decimal> {
        let bad = || MoneyError::Parse(s.to_string());
        let (neg, body) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (int, frac) = body.split_once('.').unwrap_or((body, ""));
        if int.is_empty() && frac.is_empty()
            || !int.chars().chain(frac.chars()).all(|c| c.is_ascii_digit())
        {
            return Err(bad());
        }
        let digits = format!("{int}{frac}");
        let mag: i128 = digits.parse().map_err(|_| bad())?;
        Ok(Decimal::new(
            if neg { -mag } else { mag },
            frac.len() as u32,
        ))
    }
    fn align(a: Decimal, b: Decimal) -> Res<(i128, i128, u32)> {
        let s = a.scale.max(b.scale);
        let ca = a
            .coef
            .checked_mul(pow10(s - a.scale)?)
            .ok_or(MoneyError::Overflow)?;
        let cb = b
            .coef
            .checked_mul(pow10(s - b.scale)?)
            .ok_or(MoneyError::Overflow)?;
        Ok((ca, cb, s))
    }
    pub fn checked_add(self, o: Decimal) -> Res<Decimal> {
        let (a, b, s) = Decimal::align(self, o)?;
        Ok(Decimal::new(
            a.checked_add(b).ok_or(MoneyError::Overflow)?,
            s,
        ))
    }
    pub fn checked_sub(self, o: Decimal) -> Res<Decimal> {
        self.checked_add(Decimal::new(
            o.coef.checked_neg().ok_or(MoneyError::Overflow)?,
            o.scale,
        ))
    }
    pub fn checked_mul(self, o: Decimal) -> Res<Decimal> {
        Ok(Decimal::new(
            self.coef.checked_mul(o.coef).ok_or(MoneyError::Overflow)?,
            self.scale + o.scale,
        ))
    }
    /// change the scale; going down rounds with `mode`, going up is exact
    pub fn rescale(self, scale: u32, mode: Round) -> Res<Decimal> {
        if scale >= self.scale {
            let c = self
                .coef
                .checked_mul(pow10(scale - self.scale)?)
                .ok_or(MoneyError::Overflow)?;
            Ok(Decimal::new(c, scale))
        } else {
            Ok(Decimal::new(
                div_round(self.coef, pow10(self.scale - scale)?, mode)?,
                scale,
            ))
        }
    }
    /// quotient at an explicit scale: round(self / o) with `scale` fraction digits
    pub fn checked_div(self, o: Decimal, scale: u32, mode: Round) -> Res<Decimal> {
        // self/o = (c1 / 10^s1) / (c2 / 10^s2); result coef = round(c1 * 10^(scale + s2 - s1) / c2)
        let k = scale as i64 + o.scale as i64 - self.scale as i64;
        let (num, den) = if k >= 0 {
            (
                self.coef
                    .checked_mul(pow10(k as u32)?)
                    .ok_or(MoneyError::Overflow)?,
                o.coef,
            )
        } else {
            (
                self.coef,
                o.coef
                    .checked_mul(pow10((-k) as u32)?)
                    .ok_or(MoneyError::Overflow)?,
            )
        };
        Ok(Decimal::new(div_round(num, den, mode)?, scale))
    }
}

impl PartialEq for Decimal {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == std::cmp::Ordering::Equal
    }
}

impl Eq for Decimal {}
impl PartialOrd for Decimal {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Decimal {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        let (a, b, _) = Decimal::align(*self, *o).expect("comparison operands too large");
        a.cmp(&b)
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mag = self.coef.unsigned_abs().to_string();
        let sign = if self.coef < 0 { "-" } else { "" };
        if self.scale == 0 {
            return write!(f, "{sign}{mag}");
        }
        let padded = format!("{:0>width$}", mag, width = self.scale as usize + 1);
        let (i, fr) = padded.split_at(padded.len() - self.scale as usize);
        write!(f, "{sign}{i}.{fr}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_pads_the_fraction_and_keeps_the_scale() {
        assert_eq!(Decimal::new(5, 3).to_string(), "0.005");
        assert_eq!(Decimal::new(-120, 2).to_string(), "-1.20");
    }

    #[test]
    fn rescaling_up_is_exact_and_down_rounds_by_the_mode() {
        let x = Decimal::parse("1.25").unwrap();
        assert_eq!(x.rescale(4, Round::Floor).unwrap().to_string(), "1.2500");
        assert_eq!(x.rescale(1, Round::HalfEven).unwrap().to_string(), "1.2");
        assert_eq!(x.rescale(1, Round::HalfUp).unwrap().to_string(), "1.3");
    }

    #[test]
    fn equal_values_at_different_scales_compare_equal() {
        assert_eq!(Decimal::new(250, 2), Decimal::new(25, 1));
        assert!(Decimal::new(-1, 0) < Decimal::new(1, 3));
    }
}
