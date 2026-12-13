//! Where to round: per line or per invoice, interest each month, currency conversion, and where `f64` goes wrong.

use crate::checks::Rng;
use crate::decimal::Decimal;
use crate::money::{JPY, KWD, Money, USD};
use crate::rounding::Round;

pub fn check_pitfalls(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    // 1. tax: round each line, or round the invoice total?
    let rate = Decimal::parse("0.0825").unwrap();
    let (mut differ, mut max_gap, mut baskets) = (0, 0i64, 0);
    for _ in 0..3000 {
        let lines = 1 + (rng.next() % 8) as usize;
        let items: Vec<Money> = (0..lines)
            .map(|_| Money::new(rng.range(1, 5000) * rng.range(1, 5), USD))
            .collect();
        let per_line: i64 = items
            .iter()
            .map(|m| m.apply_rate(rate, Round::HalfUp).unwrap().minor)
            .sum();
        let subtotal = items
            .iter()
            .fold(Money::new(0, USD), |a, &m| a.checked_add(m).unwrap());
        let per_invoice = subtotal.apply_rate(rate, Round::HalfUp).unwrap().minor;
        let gap = (per_line - per_invoice).abs();
        // every rounding is within half a cent, so the totals can differ by at most `lines` cents
        assert!(gap <= lines as i64, "gap {gap} lines {lines}");
        differ += (gap != 0) as i32;
        max_gap = max_gap.max(gap);
        baskets += 1;
    }
    out.push(format!(
        "tax 8.25%: per-line vs per-invoice rounding differ in {differ}/{baskets} random baskets (max gap {max_gap} cents): pick one by contract/law and write it down"
    ));
    assert!(differ > 100);
    // the textbook case
    let price = Money::new(1999, USD);
    let tax = price.apply_rate(rate, Round::HalfUp).unwrap();
    assert_eq!(tax.minor, 165); // 164.9175 cents

    // 2. compound interest: round each month (what a bank statement shows) vs one rounding at the end
    let principal = Money::new(100_000, USD); // 1000.00
    let monthly = Decimal::parse("0.05")
        .unwrap()
        .checked_div(Decimal::new(12, 0), 12, Round::HalfEven)
        .unwrap();
    let mut bal = principal;
    let mut hp = principal.as_decimal().rescale(12, Round::HalfEven).unwrap();
    for _ in 0..12 {
        bal = bal
            .checked_add(bal.apply_rate(monthly, Round::HalfEven).unwrap())
            .unwrap();
        let growth = hp
            .checked_mul(monthly)
            .unwrap()
            .rescale(12, Round::HalfEven)
            .unwrap();
        hp = hp.checked_add(growth).unwrap();
    }
    let end = Money::from_decimal(hp, USD, Round::HalfEven).unwrap();
    let float = 1000.0 * (1.0 + 0.05f64 / 12.0).powi(12);
    out.push(format!(
        "interest: 1000.00 at 5%/yr, 12 monthly periods: rounded each month {}, high precision {}, f64 {float:.6}",
        bal.as_decimal(),
        end.as_decimal()
    ));
    assert!((bal.minor - end.minor).abs() <= 12);

    // 3. currency conversion with different exponents
    let yen = Money::new(1000, JPY);
    let usd = yen
        .convert(Decimal::parse("0.0067").unwrap(), USD, Round::HalfEven)
        .unwrap();
    assert_eq!(usd.minor, 670); // 6.70 USD
    let back = usd
        .convert(Decimal::parse("149.25").unwrap(), JPY, Round::HalfEven)
        .unwrap();
    out.push(format!(
        "convert: 1000 JPY -> {} USD -> {} JPY (round trip loses {} yen)",
        usd.as_decimal(),
        back.minor,
        1000 - back.minor
    ));
    let kwd = Money::new(12_345, KWD); // 12.345 KWD
    assert_eq!(kwd.as_decimal().to_string(), "12.345");
    assert_eq!(
        kwd.convert(Decimal::parse("3.25").unwrap(), USD, Round::HalfUp)
            .unwrap()
            .minor,
        4012
    ); // 40.12125 -> 40.12

    // 4. float comparison: where f64 goes wrong
    let mut acc = 0.0f64;
    for _ in 0..1_000_000 {
        acc += 0.01;
    }
    let mut cents = 0i64;
    for _ in 0..1_000_000 {
        cents += 1;
    }
    out.push(format!(
        "f64: 0.01 added 1e6 times = {acc:.9} (drift {:.3e}); integer cents = {cents} (exact)",
        acc - 10_000.0
    ));
    assert!(acc != 10_000.0 && cents == 1_000_000);
    assert_eq!(format!("{:.2}", 1.005f64), "1.00"); // the double nearest 1.005 is below it
    assert_eq!(
        Decimal::parse("1.005")
            .unwrap()
            .rescale(2, Round::HalfUp)
            .unwrap()
            .to_string(),
        "1.01"
    );
    let mut f64_wrong = 0;
    for k in 0..5000i128 {
        let dec = Decimal::new(k, 3).rescale(2, Round::HalfUp).unwrap().coef;
        let via_f64 = ((k as f64 / 1000.0) * 100.0).round() as i128;
        f64_wrong += (dec != via_f64) as i32;
    }
    out.push(format!(
        "f64 round-to-cents of x.xxx disagrees with decimal half-up on {f64_wrong}/5000 three-digit prices"
    ));
    assert!(f64_wrong > 0);
    out
}
