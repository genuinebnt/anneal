//! The public API, used the way a reader would use it: parse amounts, do the arithmetic, round once, split, print and
//! post.

use decimal_fixed_point_money::{
    DE_DE, Decimal, EN_US, EUR, JPY, KWD, Ledger, Money, MoneyError, ROUNDS, Round, USD, allocate,
    format_money, parse_money,
};

#[test]
fn a_price_with_tax_rounds_once_at_the_end() {
    let price = parse_money("19.99", EN_US, USD).unwrap();
    let tax = price
        .apply_rate(Decimal::parse("0.0825").unwrap(), Round::HalfUp)
        .unwrap();
    let total = price.checked_add(tax).unwrap();
    assert_eq!(format_money(total, EN_US), "USD 21.64");
}

#[test]
fn a_bill_split_three_ways_loses_no_cent() {
    let shares = allocate(10_000, &[1, 1, 1]).unwrap();
    assert_eq!(shares, vec![3334, 3333, 3333]);
    assert_eq!(allocate(5, &[0, 0]), Err(MoneyError::NoWeights));
}

#[test]
fn conversion_rounds_into_the_target_currencys_minor_units() {
    let eur = Money::new(1234, EUR); // 12.34 EUR
    let yen = eur
        .convert(Decimal::parse("161.5").unwrap(), JPY, Round::HalfEven)
        .unwrap();
    assert_eq!(format_money(yen, DE_DE), "1.993 JPY"); // 1992.91
    let dinar = Money::from_decimal(Decimal::parse("1.2345").unwrap(), KWD, Round::Floor).unwrap();
    assert_eq!(dinar.as_decimal().to_string(), "1.234");
}

#[test]
fn division_needs_a_scale_and_a_mode() {
    let third = Decimal::new(1, 0);
    let three = Decimal::new(3, 0);
    let got: Vec<String> = ROUNDS
        .iter()
        .map(|&m| third.checked_div(three, 2, m).unwrap().to_string())
        .collect();
    assert_eq!(got, ["0.33", "0.33", "0.33", "0.34", "0.33"]);
    assert_eq!(
        Decimal::new(1, 0).checked_div(Decimal::new(0, 0), 2, Round::HalfUp),
        Err(MoneyError::DivisionByZero)
    );
}

#[test]
fn overflow_is_an_error_everywhere() {
    assert_eq!(
        Money::new(i64::MIN, USD).checked_sub(Money::new(1, USD)),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        Money::new(i64::MAX, USD).checked_mul_int(-2),
        Err(MoneyError::Overflow)
    );
    let big = Decimal::new(i128::MAX, 0);
    assert_eq!(
        big.checked_mul(Decimal::new(2, 0)),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        big.checked_sub(Decimal::new(-1, 0)),
        Err(MoneyError::Overflow)
    );
}

#[test]
fn a_ledger_posts_balanced_entries_and_keeps_the_total_at_zero() {
    let mut ledger = Ledger::default();
    ledger
        .post(&[("customer", 1000), ("revenue", -900), ("tax", -100)])
        .unwrap();
    assert!(ledger.post(&[("cash", 1)]).is_err());
    assert_eq!(ledger.total(), 0);
}
