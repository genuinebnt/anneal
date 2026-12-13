//! Sections 5 and 6: error-free transformations. The exact error of a product (with and without FMA), Kahan's accurate
//! 2x2 determinant, and five ways to sum: naive, Kahan, Neumaier, pairwise and exact (`fsum`).

pub(crate) fn two_prod_dekker(a: f64, b: f64) -> (f64, f64) {
    fn split(a: f64) -> (f64, f64) {
        let t = 134_217_729.0 * a; // 2^27 + 1
        let hi = t - (t - a);
        (hi, a - hi)
    }
    let p = a * b;
    let ((ah, al), (bh, bl)) = (split(a), split(b));
    (p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

pub fn two_prod_fma(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    (p, a.mul_add(b, -p)) // single rounding: exactly the error of the product
}

pub fn naive_det(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a * d - b * c
}

/// Kahan's algorithm: error at most ~1.5 ulp regardless of cancellation
pub fn kahan_det(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let w = b * c;
    let e = (-b).mul_add(c, w);
    let f = a.mul_add(d, -w);
    f + e
}

pub fn naive_sum(v: &[f64]) -> f64 {
    v.iter().sum()
}

pub(crate) fn kahan_sum(v: &[f64]) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for &x in v {
        let y = x - c;
        let t = s + y;
        c = (t - s) - y; // what was lost (algebraically zero)
        s = t;
    }
    s
}

/// Neumaier: also handles the case where the next term is larger than the running sum
pub fn neumaier_sum(v: &[f64]) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for &x in v {
        let t = s + x;
        c += if s.abs() >= x.abs() {
            (s - t) + x
        } else {
            (x - t) + s
        };
        s = t;
    }
    s + c
}

pub(crate) fn pairwise_sum(v: &[f64]) -> f64 {
    if v.len() <= 8 {
        return v.iter().sum();
    }
    let (l, r) = v.split_at(v.len() / 2);
    pairwise_sum(l) + pairwise_sum(r) // error grows like log n instead of n
}

/// Exact sum rounded once (Shewchuk's non-overlapping partials; same algorithm as Python's math.fsum)
/// An infinity or NaN among the terms decides the result. Panics if a partial sum of finite terms overflows, even when
/// the exact total would fit (math.fsum raises there too): the error terms would silently become NaN.
pub fn fsum(v: &[f64]) -> f64 {
    if v.iter().any(|x| !x.is_finite()) {
        return v.iter().filter(|x| !x.is_finite()).sum(); // inf + -inf and anything with NaN give NaN
    }
    let mut partials: Vec<f64> = vec![];
    for &x0 in v {
        let mut x = x0;
        let mut next = vec![];
        for &y0 in &partials {
            let (mut a, mut b) = (x, y0);
            if a.abs() < b.abs() {
                std::mem::swap(&mut a, &mut b);
            }
            let hi = a + b;
            assert!(hi.is_finite(), "fsum: intermediate overflow");
            let lo = b - (hi - a);
            if lo != 0.0 {
                next.push(lo);
            }
            x = hi;
        }
        next.push(x);
        partials = next;
    }
    let mut n = partials.len();
    if n == 0 {
        return 0.0;
    }
    n -= 1;
    let mut hi = partials[n];
    let mut lo = 0.0;
    while n > 0 {
        let x = hi;
        n -= 1;
        let y = partials[n];
        hi = x + y;
        lo = y - (hi - x);
        if lo != 0.0 {
            break;
        }
    }
    if n > 0 && ((lo < 0.0 && partials[n - 1] < 0.0) || (lo > 0.0 && partials[n - 1] > 0.0)) {
        let y = lo * 2.0;
        let x = hi + y;
        if y == x - hi {
            hi = x;
        }
    }
    hi
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_product_error_term_is_exact() {
        // (1 + 2^-30)^2 = 1 + 2^-29 + 2^-60: the last term does not fit in the product
        let a = 1.0 + 2f64.powi(-30);
        assert_eq!(two_prod_fma(a, a), (1.0 + 2f64.powi(-29), 2f64.powi(-60)));
        assert_eq!(two_prod_dekker(a, a), two_prod_fma(a, a));
    }

    #[test]
    fn fsum_rounds_the_exact_sum_once() {
        assert_eq!(fsum(&[0.1; 10]), 1.0);
        assert_eq!(naive_sum(&[0.1; 10]), 0.9999999999999999);
        assert_eq!(fsum(&[]), 0.0);
    }

    #[test]
    fn neumaier_survives_a_big_term_between_small_ones_and_kahan_does_not() {
        let v = [1.0, 1e100, 1.0, -1e100];
        assert_eq!((kahan_sum(&v), neumaier_sum(&v)), (0.0, 2.0));
        assert_eq!(pairwise_sum(&[1.0; 100]), 100.0);
    }
}
