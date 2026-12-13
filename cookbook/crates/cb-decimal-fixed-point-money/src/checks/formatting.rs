//! Fixed formatting cases, then 3000 random amounts that must survive format and parse in every locale.

use crate::checks::Rng;
use crate::format::{DE_DE, EN_US, FR_FR, format_money, parse_money};
use crate::money::{EUR, JPY, KWD, Money, USD};
use crate::rounding::MoneyError;

pub fn check_formatting(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    assert_eq!(
        format_money(Money::new(123_456, USD), EN_US),
        "USD 1,234.56"
    );
    assert_eq!(format_money(Money::new(-5, USD), EN_US), "-USD 0.05");
    assert_eq!(
        format_money(Money::new(123_456, EUR), DE_DE),
        "1.234,56 EUR"
    );
    assert_eq!(
        format_money(Money::new(1_234_567, JPY), EN_US),
        "JPY 1,234,567"
    );
    assert_eq!(
        format_money(Money::new(1_234_567, KWD), FR_FR),
        "1 234,567 KWD"
    );
    assert_eq!(parse_money("1,234.56", EN_US, USD).unwrap().minor, 123_456);
    assert!(
        parse_money("1.234", EN_US, USD).is_err(),
        "3 decimals for a 2-decimal currency must be rejected"
    );
    assert!(parse_money("12x", EN_US, USD).is_err() && parse_money("", EN_US, USD).is_err());
    assert_eq!(
        parse_money("-9223372036854775808", EN_US, JPY)
            .unwrap()
            .minor,
        i64::MIN
    );
    assert_eq!(
        parse_money("9223372036854775808", EN_US, JPY),
        Err(MoneyError::Overflow)
    );
    let curs = [USD, EUR, JPY, KWD];
    let locs = [EN_US, DE_DE, FR_FR];
    for _ in 0..3000 {
        let cur = curs[(rng.next() % 4) as usize];
        let loc = locs[(rng.next() % 3) as usize];
        let minor = match rng.next() % 4 {
            0 => rng.range(-1000, 1000),
            1 => rng.next() as i64,
            2 => i64::MIN + (rng.next() % 3) as i64,
            _ => i64::MAX - (rng.next() % 3) as i64,
        };
        let m = Money::new(minor, cur);
        let text = format_money(m, loc);
        assert_eq!(
            parse_money(&text, loc, cur).unwrap(),
            m,
            "round trip {text}"
        );
    }
    out.push("format/parse: 3000 random amounts (including i64::MIN/MAX) x 4 currencies x 3 locales round-trip".to_string());
    out
}
