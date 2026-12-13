//! Section 1: a float layout is (exponent bits, mantissa bits). Decode a bit pattern into sign, exponent field and
//! fraction, classify it, encode it back, and compute its exact value as an `f64`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub(crate) ebits: u32,
    pub(crate) mbits: u32,
}

pub const F64: Layout = Layout {
    ebits: 11,
    mbits: 52,
};
pub const F32: Layout = Layout {
    ebits: 8,
    mbits: 23,
};
pub const F16: Layout = Layout {
    ebits: 5,
    mbits: 10,
};
pub const MINI8: Layout = Layout { ebits: 4, mbits: 3 };

impl Layout {
    /// A layout with `ebits` exponent bits and `mbits` mantissa bits (plus the sign bit).
    pub const fn new(ebits: u32, mbits: u32) -> Layout {
        Layout { ebits, mbits }
    }
    pub fn bias(self) -> i32 {
        (1 << (self.ebits - 1)) - 1
    }
    pub fn total_bits(self) -> u32 {
        1 + self.ebits + self.mbits
    }
    pub(crate) fn exp_max_field(self) -> u64 {
        (1 << self.ebits) - 1
    }
    pub fn inf_code(self) -> u64 {
        self.exp_max_field() << self.mbits
    }
    pub fn nan_code(self) -> u64 {
        self.inf_code() | (1 << (self.mbits - 1))
    }
    pub fn emin(self) -> i32 {
        1 - self.bias()
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Class {
    Zero,
    Subnormal,
    Normal,
    Inf,
    Nan,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Parts {
    pub(crate) sign: bool,
    pub(crate) exp_field: u64,
    pub(crate) frac: u64,
    pub(crate) class: Class,
}

pub(crate) fn decode(l: Layout, bits: u64) -> Parts {
    let frac = bits & ((1 << l.mbits) - 1);
    let exp_field = (bits >> l.mbits) & l.exp_max_field();
    let sign = bits >> (l.ebits + l.mbits) & 1 == 1;
    let class = match (exp_field, frac) {
        (0, 0) => Class::Zero,
        (0, _) => Class::Subnormal,
        (e, 0) if e == l.exp_max_field() => Class::Inf,
        (e, _) if e == l.exp_max_field() => Class::Nan,
        _ => Class::Normal,
    };
    Parts {
        sign,
        exp_field,
        frac,
        class,
    }
}

pub(crate) fn encode(l: Layout, p: &Parts) -> u64 {
    (p.sign as u64) << (l.ebits + l.mbits) | p.exp_field << l.mbits | p.frac
}

fn pow2(e: i32) -> f64 {
    // exact power of two for e in the normal f64 range
    assert!((-1022..=1023).contains(&e));
    f64::from_bits(((e + 1023) as u64) << 52)
}

/// sig * 2^e, exact when representable (every layout up to f64 is)
fn ldexp(sig: u64, e: i32) -> f64 {
    if e < -1000 {
        sig as f64 * pow2(e + 100) * pow2(-100) // first product is normal and exact; second lands exactly
    } else {
        sig as f64 * pow2(e)
    }
}

/// Exact value of a code as f64 (all layouts with <= 11 exponent bits and <= 52 mantissa bits fit).
pub fn value(l: Layout, bits: u64) -> f64 {
    let p = decode(l, bits);
    let mag = match p.class {
        Class::Zero => 0.0,
        Class::Subnormal => ldexp(p.frac, l.emin() - l.mbits as i32),
        Class::Normal => ldexp(
            (1 << l.mbits) | p.frac,
            p.exp_field as i32 - l.bias() - l.mbits as i32,
        ),
        Class::Inf => f64::INFINITY,
        Class::Nan => return f64::NAN,
    };
    if p.sign { -mag } else { mag }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_constants_give_the_ieee_biases() {
        assert_eq!(
            (F64.bias(), F32.bias(), F16.bias(), MINI8.bias()),
            (1023, 127, 15, 7)
        );
        assert_eq!(F64.emin(), -1022);
    }

    #[test]
    fn decode_classifies_the_special_codes() {
        assert_eq!(decode(F16, 0x0000).class, Class::Zero);
        assert_eq!(decode(F16, 0x0001).class, Class::Subnormal);
        assert_eq!(decode(F16, 0x7C00).class, Class::Inf);
        assert_eq!(decode(F16, 0x7E00).class, Class::Nan);
        assert!(decode(F16, 0x8000).sign);
    }

    #[test]
    fn subnormal_values_are_multiples_of_the_smallest_step() {
        assert_eq!(value(MINI8, 1), 2f64.powi(-9)); // emin -6, three mantissa bits
        assert_eq!(value(MINI8, 7), 7.0 * 2f64.powi(-9));
        assert_eq!(value(MINI8, 8), 2f64.powi(-6)); // the first normal
    }
}
