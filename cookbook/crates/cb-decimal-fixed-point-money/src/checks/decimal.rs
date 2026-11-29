//! `Decimal` on random triples: exact arithmetic is associative, display and parse round-trip, and rounding after each
//! multiply is not associative. Plus overflow and currency mismatch as errors.

use crate::checks::Rng;
use crate::decimal::Decimal;
use crate::money::{EUR, Money, USD};
use crate::rounding::{MoneyError, Round};

pub fn check_decimal(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let (mut assoc_exact, mut assoc_rounded_diff) = (0, 0);
    for _ in 0..3000 {
        let mk = |rng: &mut Rng| {
            Decimal::new(rng.range(-99_999, 99_999) as i128, (rng.next() % 5) as u32)
        };
        let (a, b, c) = (mk(rng), mk(rng), mk(rng));
        // exact decimal arithmetic IS associative and commutative
        assert_eq!(
            a.checked_add(b).unwrap().checked_add(c).unwrap(),
            a.checked_add(b.checked_add(c).unwrap()).unwrap()
        );
        assert_eq!(
            a.checked_mul(b).unwrap().checked_mul(c).unwrap(),
            a.checked_mul(b.checked_mul(c).unwrap()).unwrap()
        );
        assert_eq!(a.checked_add(b).unwrap(), b.checked_add(a).unwrap());
        assert_eq!(a.checked_sub(a).unwrap(), Decimal::new(0, 0));
        assoc_exact += 1;
        // parse(display(x)) round trip, including scale
        let s = a.to_string();
        let back = Decimal::parse(&s).unwrap();
        assert!(
            back == a && back.scale == a.scale && back.to_string() == s,
            "round trip {s}"
        );
        // rounding after each multiplication is NOT associative
        let r = |x: Decimal| x.rescale(2, Round::HalfUp).unwrap();
        let left = r(r(a.checked_mul(b).unwrap()).checked_mul(c).unwrap());
        let right = r(a.checked_mul(r(b.checked_mul(c).unwrap())).unwrap());
        assoc_rounded_diff += (left != right) as i32;
        // division then multiplication back stays within one unit of the target scale
        if b.coef != 0 {
            let q = a.checked_div(b, 6, Round::HalfEven).unwrap();
            let back = q.checked_mul(b).unwrap();
            let err = back.checked_sub(a).unwrap();
            let bound = Decimal::new(b.coef.abs(), b.scale + 6); // |b| * 10^-6 (half-ulp bound with slack)
            assert!(
                Decimal::new(err.coef.abs(), err.scale) <= bound,
                "division error bound"
            );
        }
    }
    out.push(format!(
        "decimal: {assoc_exact} random triples: exact add/mul associative and display/parse round trip; {assoc_rounded_diff} triples gave different results when rounding after each multiply"
    ));
    assert!(assoc_rounded_diff > 0);
    assert_eq!(Decimal::parse("-0.05").unwrap().to_string(), "-0.05");
    assert!(
        Decimal::parse("1.2.3").is_err()
            && Decimal::parse("").is_err()
            && Decimal::parse("abc").is_err()
    );
    assert_eq!(
        Decimal::parse("2.50").unwrap(),
        Decimal::parse("2.5").unwrap()
    );
    assert_eq!(
        Decimal::new(1, 0)
            .checked_div(Decimal::new(3, 0), 4, Round::HalfUp)
            .unwrap()
            .to_string(),
        "0.3333"
    );
    assert_eq!(
        Decimal::new(2, 0)
            .checked_div(Decimal::new(3, 0), 4, Round::HalfUp)
            .unwrap()
            .to_string(),
        "0.6667"
    );
    assert_eq!(
        Decimal::new(1, 0).checked_div(Decimal::new(0, 0), 2, Round::HalfUp),
        Err(MoneyError::DivisionByZero)
    );
    // overflow is an error, not a wrap
    assert_eq!(
        Decimal::new(i128::MAX, 0).checked_add(Decimal::new(1, 0)),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        Money::new(i64::MAX, USD).checked_add(Money::new(1, USD)),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        Money::new(i64::MAX, USD).checked_mul_int(2),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        Money::new(1, USD).checked_add(Money::new(1, EUR)),
        Err(MoneyError::CurrencyMismatch("USD", "EUR"))
    );
    out
}
