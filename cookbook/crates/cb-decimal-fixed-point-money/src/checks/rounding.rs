//! `div_round` checked exhaustively, the bias of half-up on ties, and `allocate` on random splits.

use crate::checks::Rng;
use crate::money::allocate;
use crate::rounding::{MoneyError, ROUNDS, Round, div_round};

pub fn exhaustive_rounding() -> Vec<String> {
    let mut out = Vec::new();
    let mut checked = 0;
    for n in -60i128..=60 {
        for d in (-12i128..=12).filter(|&d| d != 0) {
            let x = n as f64 / d as f64;
            let (lo, hi) = (x.floor() as i128, x.ceil() as i128);
            let is_int = lo == hi;
            // exact tie test, independent of div_round: x == lo + 1/2  <=>  2n == (2lo+1) d
            let tie = !is_int && 2 * n == (2 * lo + 1) * d;
            for mode in ROUNDS {
                let want = if is_int {
                    lo
                } else {
                    match mode {
                        Round::Floor => lo,
                        Round::Ceil => hi,
                        Round::TowardZero => {
                            if x < 0.0 {
                                hi
                            } else {
                                lo
                            }
                        }
                        Round::HalfUp => {
                            if tie {
                                if x > 0.0 { hi } else { lo }
                            } else {
                                x.round() as i128
                            }
                        }
                        Round::HalfEven => {
                            if tie {
                                if lo % 2 == 0 { lo } else { hi }
                            } else {
                                x.round() as i128
                            }
                        }
                    }
                };
                assert_eq!(div_round(n, d, mode).unwrap(), want, "{n}/{d} {mode:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(
        div_round(1, 0, Round::HalfUp),
        Err(MoneyError::DivisionByZero)
    );
    assert_eq!(
        div_round(i128::MIN, -1, Round::Floor),
        Err(MoneyError::Overflow)
    );
    out.push(format!(
        "rounding: {checked} (n, d, mode) cases of div_round match the float-floor + exact-tie reference"
    ));
    // table for the classic ties
    out.push("   x    half-up  half-even  floor  ceil  toward0".to_string());
    for twice in [-5i128, -3, -1, 1, 3, 5] {
        let r: Vec<i128> = ROUNDS
            .iter()
            .map(|&m| div_round(twice, 2, m).unwrap())
            .collect();
        out.push(format!(
            "{:>5.1}  {:>7}  {:>9}  {:>5}  {:>4}  {:>7}",
            twice as f64 / 2.0,
            r[0],
            r[1],
            r[2],
            r[3],
            r[4]
        ));
    }
    out
}

pub fn tie_bias() -> Vec<String> {
    let mut out = Vec::new();
    // 1000 amounts x.5 minor units: half-up always rounds away, half-even alternates, so its errors cancel
    let (mut exact_twice, mut up, mut even) = (0i128, 0i128, 0i128);
    for x in 0..1000i128 {
        let twice = 2 * x + 1; // value (2x+1)/2 = x + 0.5
        exact_twice += twice;
        up += div_round(twice, 2, Round::HalfUp).unwrap();
        even += div_round(twice, 2, Round::HalfEven).unwrap();
    }
    out.push(format!(
        "1000 ties: exact total {} minor units, half-up {up} (bias +{}), half-even {even} (bias {})",
        exact_twice / 2,
        up - exact_twice / 2,
        even - exact_twice / 2
    ));
    assert_eq!(up - exact_twice / 2, 500);
    assert_eq!(even, exact_twice / 2);
    out
}

pub fn check_allocation(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let (mut naive_wrong, mut cases) = (0, 0);
    for _ in 0..3000 {
        let n = 1 + (rng.next() % 6) as usize;
        let mut weights: Vec<u64> = (0..n).map(|_| rng.next() % 50).collect();
        if weights.iter().all(|&w| w == 0) {
            weights[0] = 1;
        }
        let total = rng.range(-100_000, 100_000);
        let shares = allocate(total, &weights).unwrap();
        let w_sum: i128 = weights.iter().map(|&w| w as i128).sum();
        assert_eq!(
            shares.iter().map(|&s| s as i128).sum::<i128>(),
            total as i128,
            "shares must sum to the total"
        );
        for (i, &s) in shares.iter().enumerate() {
            let exact_num = total as i128 * weights[i] as i128; // share = exact_num / w_sum
            let (fl, ce) = (
                exact_num.div_euclid(w_sum),
                -((-exact_num).div_euclid(w_sum)),
            );
            assert!(
                s as i128 == fl || s as i128 == ce,
                "share {s} must be floor or ceil of exact {exact_num}/{w_sum}"
            );
            if weights[i] == 0 {
                assert_eq!(s, 0, "zero weight gets nothing");
            }
        }
        let neg = allocate(-total, &weights).unwrap();
        assert!(
            neg.iter().zip(&shares).all(|(a, b)| *a == -*b),
            "sign symmetric"
        );
        // compare with naive "round every share" which does NOT preserve the sum
        let naive: i64 = weights
            .iter()
            .map(|&w| div_round(total as i128 * w as i128, w_sum, Round::HalfUp).unwrap() as i64)
            .sum();
        cases += 1;
        naive_wrong += (naive != total) as i32;
    }
    assert_eq!(allocate(1, &[0, 0]), Err(MoneyError::NoWeights));
    assert_eq!(allocate(100, &[1, 1, 1]).unwrap(), vec![34, 33, 33]);
    assert_eq!(allocate(5, &[1, 1]).unwrap(), vec![3, 2]);
    out.push(format!(
        "allocate: 3000 random splits sum exactly; naive rounding of each share missed the total in {naive_wrong}/{cases} cases"
    ));
    assert!(naive_wrong > 100);
    out
}
