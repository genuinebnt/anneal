//! Formatting and parsing with three small locales. Parsing refuses more fraction digits than the currency has, instead
//! of rounding them away.

use crate::money::{Currency, Money};
use crate::rounding::{MoneyError, Res};

#[derive(Clone, Copy)]
pub struct Locale {
    decimal: char,
    group: char,
    symbol_first: bool,
}

pub const EN_US: Locale = Locale {
    decimal: '.',
    group: ',',
    symbol_first: true,
};
pub const DE_DE: Locale = Locale {
    decimal: ',',
    group: '.',
    symbol_first: false,
};
pub(crate) const FR_FR: Locale = Locale {
    decimal: ',',
    group: ' ',
    symbol_first: false,
};

fn symbol(cur: Currency) -> &'static str {
    cur.code
}

pub fn format_money(m: Money, loc: Locale) -> String {
    let digits = m.minor.unsigned_abs().to_string();
    let exp = m.cur.exp as usize;
    let padded = format!("{:0>w$}", digits, w = exp + 1);
    let (int, frac) = padded.split_at(padded.len() - exp);
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(loc.group);
        }
        grouped.push(ch);
    }
    let num = if exp == 0 {
        grouped
    } else {
        format!("{grouped}{}{frac}", loc.decimal)
    };
    let sign = if m.minor < 0 { "-" } else { "" };
    if loc.symbol_first {
        format!("{sign}{} {num}", symbol(m.cur))
    } else {
        format!("{sign}{num} {}", symbol(m.cur))
    }
}

pub fn parse_money(s: &str, loc: Locale, cur: Currency) -> Res<Money> {
    let bad = || MoneyError::Parse(s.to_string());
    let t = s.trim().replace(symbol(cur), "");
    let t = t.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim()),
        None => (false, t),
    };
    let (int, frac) = match t.split_once(loc.decimal) {
        Some((i, f)) => (i, f),
        None => (t, ""),
    };
    let int: String = int.chars().filter(|&c| c != loc.group).collect();
    if int.is_empty()
        || !int.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
    {
        return Err(bad());
    }
    if frac.len() > cur.exp as usize
        || (cur.exp > 0
            && frac.len() != cur.exp as usize
            && s.contains(loc.decimal)
            && frac.is_empty())
    {
        return Err(bad()); // never round silently while parsing
    }
    let frac = format!("{frac:0<w$}", w = cur.exp as usize);
    let mag: u128 = format!("{int}{frac}").parse().map_err(|_| bad())?;
    let minor = if neg {
        if mag > 1u128 << 63 {
            return Err(MoneyError::Overflow);
        }
        (-(mag as i128)) as i64
    } else {
        i64::try_from(mag).map_err(|_| MoneyError::Overflow)?
    };
    Ok(Money::new(minor, cur))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::{JPY, USD};

    #[test]
    fn a_currency_without_minor_units_prints_no_decimal_separator() {
        assert_eq!(format_money(Money::new(1000, JPY), DE_DE), "1.000 JPY");
    }

    #[test]
    fn parsing_never_rounds_away_a_digit() {
        assert!(parse_money("0.125", EN_US, USD).is_err());
        assert_eq!(parse_money("0.1", EN_US, USD), Ok(Money::new(10, USD)));
        assert!(parse_money("5,5", EN_US, JPY).is_ok_and(|m| m == Money::new(55, JPY)));
    }
}
