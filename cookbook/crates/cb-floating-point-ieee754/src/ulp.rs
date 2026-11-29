//! Section 3: the next float up and down by bit twiddling, the ulp, a monotone integer key for comparing floats, the
//! distance in ulps, and the tolerance test that combines relative and absolute error.

pub fn next_up(x: f64) -> f64 {
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits(1);
    }
    let b = x.to_bits();
    f64::from_bits(if x > 0.0 { b + 1 } else { b - 1 })
}

pub fn next_down(x: f64) -> f64 {
    -next_up(-x)
}

pub fn ulp(x: f64) -> f64 {
    next_up(x.abs()) - x.abs()
}

/// monotone key: float order == integer order, -0.0 and +0.0 share key 0
pub fn order_key(x: f64) -> i64 {
    let b = x.to_bits() as i64;
    if b < 0 { i64::MIN - b } else { b }
}

pub fn ulps_between(a: f64, b: f64) -> u64 {
    (order_key(a) as i128 - order_key(b) as i128).unsigned_abs() as u64
}

/// the tolerance recipe: absolute for values near zero, relative elsewhere, ulps as a stricter alternative
pub fn approx_eq(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    if a == b {
        return true; // includes equal infinities, whose difference is NaN
    }
    // otherwise an infinity must never pass: `rel * inf` is an infinite tolerance
    a.is_finite() && b.is_finite() && (a - b).abs() <= abs.max(rel * a.abs().max(b.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_up_steps_from_zero_to_the_smallest_subnormal_and_from_max_to_infinity() {
        assert_eq!(next_up(0.0), 5e-324);
        assert_eq!(next_up(-0.0), 5e-324);
        assert_eq!(next_up(f64::MAX), f64::INFINITY);
        assert_eq!(next_down(5e-324), 0.0);
    }

    #[test]
    fn the_order_key_sorts_like_the_floats() {
        let xs = [
            f64::NEG_INFINITY,
            -1.0,
            -5e-324,
            0.0,
            5e-324,
            1.0,
            f64::INFINITY,
        ];
        assert!(xs.windows(2).all(|w| order_key(w[0]) < order_key(w[1])));
        assert_eq!(order_key(-0.0), order_key(0.0));
    }

    #[test]
    fn approx_eq_uses_the_absolute_tolerance_near_zero() {
        assert!(approx_eq(1e-17, -1e-17, 1e-12, 1e-15));
        assert!(!approx_eq(1e-17, -1e-17, 1e-12, 0.0));
    }
}
