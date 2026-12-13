//! Section 2: the 8-bit minifloat checked exhaustively in every mode, binary16 on random pairs, and ties to even.

use crate::checks::reference::{RefTable, same_code};
use crate::checks::{Rng, panics};
use crate::layout::{F16, Layout, MINI8, value};
use crate::soft::{MODES, Mode, make, soft_add, soft_mul};

pub fn exhaustive_minifloat() -> Vec<String> {
    let mut out = Vec::new();
    let l = MINI8;
    let table = RefTable::new(l);
    let mut checked = 0u64;
    for mode in MODES {
        for a in 0..256u64 {
            for b in 0..256u64 {
                let (x, y) = (value(l, a), value(l, b));
                // reference: exact f64 op (exact for 4-bit significands), then table rounding
                let mut sum = x + y;
                if sum == 0.0 && sum.is_finite() && !x.is_nan() && !y.is_nan() {
                    sum = if x.is_sign_negative() == y.is_sign_negative() {
                        x
                    } else if mode == Mode::Down {
                        -0.0
                    } else {
                        0.0
                    };
                }
                let want_add = if sum.is_nan() {
                    l.nan_code()
                } else if sum.is_infinite() {
                    make(l, sum < 0.0, l.inf_code())
                } else {
                    table.round(sum, mode)
                };
                let got_add = soft_add(l, a, b, mode);
                assert!(
                    same_code(l, got_add, want_add),
                    "add {a:#x}+{b:#x} mode {mode:?}: got {got_add:#x} want {want_add:#x}"
                );
                let prod = x * y;
                let want_mul = if prod.is_nan() {
                    l.nan_code()
                } else if prod.is_infinite() {
                    make(l, prod < 0.0, l.inf_code())
                } else {
                    table.round(prod, mode)
                };
                let got_mul = soft_mul(l, a, b, mode);
                assert!(
                    same_code(l, got_mul, want_mul),
                    "mul {a:#x}*{b:#x} mode {mode:?}: got {got_mul:#x} want {want_mul:#x}"
                );
                checked += 2;
            }
        }
    }
    out.push(format!(
        "minifloat 1-4-3: {checked} soft add/mul results (65536 pairs x 5 modes x 2 ops) equal the table reference"
    ));
    // bfloat16 (1-8-7) needs far more than 128 bits to align exactly: refused, not silently wrong
    let bfloat16 = Layout { ebits: 8, mbits: 7 };
    assert!(panics(|| {
        soft_add(bfloat16, 127 << 7, 1, Mode::NearestEven);
    }));
    // tie-to-even in action: 1 + 2^-4 is a tie between 1.0 and 1.125 -> even mantissa (1.0); 1.125 + 2^-4 -> 1.25
    let one = 0x38; // exp field 7, frac 0
    let tiny = soft_mul(l, one, make(l, false, 0x18), Mode::NearestEven); // 2^-4 is code exp field 3
    assert_eq!(value(l, tiny), 0.0625);
    assert_eq!(value(l, soft_add(l, one, tiny, Mode::NearestEven)), 1.0);
    assert_eq!(value(l, soft_add(l, one, tiny, Mode::NearestAway)), 1.125);
    assert_eq!(value(l, soft_add(l, one, tiny, Mode::Up)), 1.125);
    // bias of nearest-away vs nearest-even when repeatedly adding a tie
    let (mut even, mut away) = (one, one);
    for _ in 0..8 {
        even = soft_add(l, even, tiny, Mode::NearestEven);
        away = soft_add(l, away, tiny, Mode::NearestAway);
    }
    out.push(format!(
        "  adding 2^-4 eight times to 1.0 (exact answer 1.5): nearest-even {} (stalls on ties), nearest-away {}",
        value(l, even),
        value(l, away)
    ));
    out
}

pub fn random_binary16(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let l = F16;
    let table = RefTable::new(l);
    for _ in 0..30_000 {
        let (a, b) = (rng.next() & 0xFFFF, rng.next() & 0xFFFF);
        let mode = MODES[(rng.next() % 5) as usize];
        let (x, y) = (value(l, a), value(l, b));
        let want = |v: f64| {
            if v.is_nan() {
                l.nan_code()
            } else if v.is_infinite() {
                make(l, v < 0.0, l.inf_code())
            } else {
                table.round(v, mode)
            }
        };
        let s = x + y; // exact in f64: binary16 values span < 53 bits
        if s != 0.0 {
            assert!(
                same_code(l, soft_add(l, a, b, mode), want(s)),
                "f16 add {a:#x} {b:#x} {mode:?}"
            );
        }
        let p = x * y;
        if p != 0.0 {
            assert!(
                same_code(l, soft_mul(l, a, b, mode), want(p)),
                "f16 mul {a:#x} {b:#x} {mode:?}"
            );
        }
    }
    out.push("binary16: 30000 random pairs/modes soft add+mul == table reference (65504 max, 2^-24 smallest subnormal)".to_string());
    out
}
