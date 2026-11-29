//! Random i32/i64 expression trees for the differential test. Each tree can be emitted as wasm instructions or
//! evaluated directly in Rust (the oracle), with the same trap rules as the spec.

use crate::assembler::{Asm, I32, I64_EQZ};
use crate::corpus::Rng;
use crate::types::Trap;

pub(crate) enum E32 {
    C(i32),
    P(u32),
    Un(u8, Box<E32>),
    Bin(u8, Box<E32>, Box<E32>),
    Cmp64(u8, Box<E64>, Box<E64>),
    Wrap(Box<E64>),
    Eqz64(Box<E64>),
    If(Box<E32>, Box<E32>, Box<E32>),
    Sel(Box<E32>, Box<E32>, Box<E32>),
}
pub(crate) enum E64 {
    C(i64),
    P(u32),
    Un(u8, Box<E64>),
    Bin(u8, Box<E64>, Box<E64>),
    Ext(bool, Box<E32>),
}

pub(crate) fn gen32(r: &mut Rng, d: u32) -> E32 {
    let leaf = d == 0 || r.below(4) == 0;
    if leaf {
        return if r.below(2) == 0 {
            E32::C(r.interesting32())
        } else {
            E32::P(r.below(3) as u32)
        };
    }
    let sub = |r: &mut Rng| Box::new(gen32(r, d - 1));
    match r.below(8) {
        0 => E32::Un([0x45, 0x67, 0x68, 0x69][r.below(4)], sub(r)),
        1 | 2 => E32::Bin(0x6A + r.below(15) as u8, sub(r), sub(r)),
        3 => E32::Cmp64(
            0x51 + r.below(10) as u8,
            Box::new(gen64(r, d - 1)),
            Box::new(gen64(r, d - 1)),
        ),
        4 => E32::Wrap(Box::new(gen64(r, d - 1))),
        5 => E32::Eqz64(Box::new(gen64(r, d - 1))),
        6 => E32::If(sub(r), sub(r), sub(r)),
        _ => E32::Sel(sub(r), sub(r), sub(r)),
    }
}
pub(crate) fn gen64(r: &mut Rng, d: u32) -> E64 {
    if d == 0 || r.below(4) == 0 {
        return if r.below(2) == 0 {
            E64::C(r.interesting64())
        } else {
            E64::P(3 + r.below(2) as u32)
        };
    }
    match r.below(5) {
        0 => E64::Un(0x79 + r.below(3) as u8, Box::new(gen64(r, d - 1))),
        1 | 2 => E64::Bin(
            0x7C + r.below(15) as u8,
            Box::new(gen64(r, d - 1)),
            Box::new(gen64(r, d - 1)),
        ),
        _ => E64::Ext(r.below(2) == 0, Box::new(gen32(r, d - 1))),
    }
}

pub(crate) fn emit32(e: &E32, a: &mut Asm) {
    match e {
        E32::C(v) => {
            a.i32c(*v);
        }
        E32::P(i) => {
            a.local_get(*i);
        }
        E32::Un(op, x) => {
            emit32(x, a);
            a.op(*op);
        }
        E32::Bin(op, x, y) => {
            emit32(x, a);
            emit32(y, a);
            a.op(*op);
        }
        E32::Cmp64(op, x, y) => {
            emit64(x, a);
            emit64(y, a);
            a.op(*op);
        }
        E32::Wrap(x) => {
            emit64(x, a);
            a.op(0xA7);
        }
        E32::Eqz64(x) => {
            emit64(x, a);
            a.op(I64_EQZ);
        }
        E32::If(c, t, f) => {
            emit32(c, a);
            a.if_(I32);
            emit32(t, a);
            a.else_();
            emit32(f, a);
            a.end();
        }
        E32::Sel(x, y, c) => {
            emit32(x, a);
            emit32(y, a);
            emit32(c, a);
            a.op(0x1B);
        }
    }
}
pub(crate) fn emit64(e: &E64, a: &mut Asm) {
    match e {
        E64::C(v) => {
            a.i64c(*v);
        }
        E64::P(i) => {
            a.local_get(*i);
        }
        E64::Un(op, x) => {
            emit64(x, a);
            a.op(*op);
        }
        E64::Bin(op, x, y) => {
            emit64(x, a);
            emit64(y, a);
            a.op(*op);
        }
        E64::Ext(signed, x) => {
            emit32(x, a);
            a.op(if *signed { 0xAC } else { 0xAD });
        }
    }
}

/// Oracle for i32 binary ops, deliberately written differently from the interpreter: widen to i64 and truncate.
fn oracle_bin32(op: u8, a: i32, b: i32) -> Result<i32, Trap> {
    let (x, y) = (a as i64, b as i64);
    let (ux, uy) = (a as u32 as u64, b as u32 as u64);
    let k = (uy & 31) as u32;
    Ok(match op {
        0x6A => (x + y) as i32,
        0x6B => (x - y) as i32,
        0x6C => (x * y) as i32,
        0x6D | 0x6F if y == 0 => return Err(Trap::DivByZero),
        0x6D if x / y == 1 << 31 => return Err(Trap::IntOverflow),
        0x6D => (x / y) as i32,
        0x6F => (x % y) as i32,
        0x6E | 0x70 if uy == 0 => return Err(Trap::DivByZero),
        0x6E => (ux / uy) as i32,
        0x70 => (ux % uy) as i32,
        0x71 => a & b,
        0x72 => a | b,
        0x73 => a ^ b,
        0x74 => (ux << k) as u32 as i32,
        0x75 => (x >> k) as i32,
        0x76 => (ux >> k) as i32,
        0x77 => ((ux << k) | (ux >> (32 - k))) as u32 as i32,
        _ => ((ux >> k) | (ux << (32 - k))) as u32 as i32,
    })
}
fn oracle_bin64(op: u8, a: i64, b: i64) -> Result<i64, Trap> {
    let (x, y) = (a as i128, b as i128);
    let (ux, uy) = (a as u64 as u128, b as u64 as u128);
    let k = (uy & 63) as u32;
    Ok(match op {
        0x7C => (x + y) as i64,
        0x7D => (x - y) as i64,
        0x7E => (x * y) as i64,
        0x7F | 0x81 if y == 0 => return Err(Trap::DivByZero),
        0x7F if x / y == 1 << 63 => return Err(Trap::IntOverflow),
        0x7F => (x / y) as i64,
        0x81 => (x % y) as i64,
        0x80 | 0x82 if uy == 0 => return Err(Trap::DivByZero),
        0x80 => (ux / uy) as i64,
        0x82 => (ux % uy) as i64,
        0x83 => a & b,
        0x84 => a | b,
        0x85 => a ^ b,
        0x86 => (ux << k) as u64 as i64,
        0x87 => (x >> k) as i64,
        0x88 => (ux >> k) as i64,
        0x89 => ((ux << k) | (ux >> (64 - k))) as u64 as i64,
        _ => ((ux >> k) | (ux << (64 - k))) as u64 as i64,
    })
}
fn oracle_cmp64(op: u8, a: i64, b: i64) -> bool {
    let (ua, ub) = (a as u64, b as u64);
    match op {
        0x51 => a == b,
        0x52 => a != b,
        0x53 => a < b,
        0x54 => ua < ub,
        0x55 => a > b,
        0x56 => ua > ub,
        0x57 => a <= b,
        0x58 => ua <= ub,
        0x59 => a >= b,
        _ => ua >= ub,
    }
}

pub(crate) fn eval32(e: &E32, p: &([i32; 3], [i64; 2])) -> Result<i32, Trap> {
    Ok(match e {
        E32::C(v) => *v,
        E32::P(i) => p.0[*i as usize],
        E32::Un(op, x) => {
            let v = eval32(x, p)?;
            match op {
                0x45 => (v == 0) as i32,
                0x67 => v.leading_zeros() as i32,
                0x68 => v.trailing_zeros() as i32,
                _ => v.count_ones() as i32,
            }
        }
        E32::Bin(op, x, y) => oracle_bin32(*op, eval32(x, p)?, eval32(y, p)?)?,
        E32::Cmp64(op, x, y) => oracle_cmp64(*op, eval64(x, p)?, eval64(y, p)?) as i32,
        E32::Wrap(x) => eval64(x, p)? as i32,
        E32::Eqz64(x) => (eval64(x, p)? == 0) as i32,
        E32::If(c, t, f) => {
            if eval32(c, p)? != 0 {
                eval32(t, p)?
            } else {
                eval32(f, p)?
            }
        }
        E32::Sel(x, y, c) => {
            let (a, b, c) = (eval32(x, p)?, eval32(y, p)?, eval32(c, p)?);
            if c != 0 { a } else { b }
        }
    })
}
pub(crate) fn eval64(e: &E64, p: &([i32; 3], [i64; 2])) -> Result<i64, Trap> {
    Ok(match e {
        E64::C(v) => *v,
        E64::P(i) => p.1[*i as usize - 3],
        E64::Un(op, x) => {
            let v = eval64(x, p)?;
            (match op {
                0x79 => v.leading_zeros(),
                0x7A => v.trailing_zeros(),
                _ => v.count_ones(),
            }) as i64
        }
        E64::Bin(op, x, y) => oracle_bin64(*op, eval64(x, p)?, eval64(y, p)?)?,
        E64::Ext(true, x) => eval32(x, p)? as i64,
        E64::Ext(false, x) => eval32(x, p)? as u32 as i64,
    })
}
