//! Execution: the interpreter loop and the integer arithmetic.
//!
//! `br n` copies the label's values down to its height, pops labels and jumps. Traps come back as a `Result` error:
//! division by zero, `i32::MIN / -1`, out-of-bounds memory (computed in u64 so `addr + offset` cannot wrap), a bad
//! `call_indirect`, the call-depth limit, and a FUEL counter that stops infinite loops. Shift counts are taken modulo
//! the width, rotates likewise, and `rem_s(MIN, -1)` is 0, not a trap.

use std::cmp::Ordering;

use crate::instance::{Instance, Label};
use crate::module::{Instr, load_info, store_info};
use crate::types::{Trap, ValType};
use crate::{MAX_DEPTH, MAX_PAGES, PAGE};

fn cmp_result(k: u8, s: Ordering, u: Ordering) -> bool {
    use Ordering::*;
    match k {
        0 => u == Equal,
        1 => u != Equal,
        2 => s == Less,
        3 => u == Less,
        4 => s == Greater,
        5 => u == Greater,
        6 => s != Greater,
        7 => u != Greater,
        8 => s != Less,
        _ => u != Less,
    }
}

fn bin32(op: u8, a: u32, b: u32) -> Result<u32, Trap> {
    let (x, y) = (a as i32, b as i32);
    Ok(match op {
        0x6A => a.wrapping_add(b),
        0x6B => a.wrapping_sub(b),
        0x6C => a.wrapping_mul(b),
        0x6D => match (b, x == i32::MIN && y == -1) {
            (0, _) => return Err(Trap::DivByZero),
            (_, true) => return Err(Trap::IntOverflow),
            _ => (x / y) as u32,
        },
        0x6E => a.checked_div(b).ok_or(Trap::DivByZero)?,
        0x6F => match b {
            0 => return Err(Trap::DivByZero),
            _ => x.wrapping_rem(y) as u32, // MIN % -1 == 0, no trap
        },
        0x70 => a.checked_rem(b).ok_or(Trap::DivByZero)?,
        0x71 => a & b,
        0x72 => a | b,
        0x73 => a ^ b,
        0x74 => a.wrapping_shl(b), // wrapping_shl masks the count by width-1: "count mod 32"
        0x75 => x.wrapping_shr(b) as u32,
        0x76 => a.wrapping_shr(b),
        0x77 => a.rotate_left(b % 32),
        _ => a.rotate_right(b % 32),
    })
}

fn bin64(op: u8, a: u64, b: u64) -> Result<u64, Trap> {
    let (x, y) = (a as i64, b as i64);
    let c = b as u32;
    Ok(match op {
        0x7C => a.wrapping_add(b),
        0x7D => a.wrapping_sub(b),
        0x7E => a.wrapping_mul(b),
        0x7F => match (b, x == i64::MIN && y == -1) {
            (0, _) => return Err(Trap::DivByZero),
            (_, true) => return Err(Trap::IntOverflow),
            _ => (x / y) as u64,
        },
        0x80 => a.checked_div(b).ok_or(Trap::DivByZero)?,
        0x81 => match b {
            0 => return Err(Trap::DivByZero),
            _ => x.wrapping_rem(y) as u64,
        },
        0x82 => a.checked_rem(b).ok_or(Trap::DivByZero)?,
        0x83 => a & b,
        0x84 => a | b,
        0x85 => a ^ b,
        0x86 => a.wrapping_shl(c),
        0x87 => x.wrapping_shr(c) as u64,
        0x88 => a.wrapping_shr(c),
        0x89 => a.rotate_left((b % 64) as u32),
        _ => a.rotate_right((b % 64) as u32),
    })
}

impl Instance<'_> {
    pub(crate) fn invoke(&mut self, fidx: u32, depth: u32) -> Result<(), Trap> {
        if depth >= MAX_DEPTH {
            return Err(Trap::CallStackExhausted);
        }
        let m = self.m; // copy of the shared reference: borrowing `m` does not borrow `self`
        let func = &m.funcs[fidx as usize];
        let ty = &m.types[func.type_idx as usize];
        let nres = ty.results.len();
        let base = self.stack.len() - ty.params.len(); // arguments are already the first locals
        self.stack
            .resize(base + ty.params.len() + func.locals.len(), 0);
        let lb = self.labels.len();
        let body = &func.body;
        self.labels.push(Label {
            cont: body.len(),
            height: self.stack.len(),
            arity: nres as u32,
            is_loop: false,
        });
        let mut pc = 0usize;
        while pc < body.len() {
            if self.fuel == 0 {
                return Err(Trap::OutOfFuel);
            }
            self.fuel -= 1;
            match &body[pc] {
                Instr::Unreachable => return Err(Trap::Unreachable),
                Instr::Nop => pc += 1,
                Instr::Block { result, end } => {
                    let l = Label {
                        cont: *end as usize + 1,
                        height: self.stack.len(),
                        arity: result.is_some() as u32,
                        is_loop: false,
                    };
                    self.labels.push(l);
                    pc += 1;
                }
                Instr::Loop { .. } => {
                    self.labels.push(Label {
                        cont: pc + 1,
                        height: self.stack.len(),
                        arity: 0,
                        is_loop: true,
                    });
                    pc += 1;
                }
                Instr::If { result, else_, end } => {
                    let c = self.pop32();
                    let l = Label {
                        cont: *end as usize + 1,
                        height: self.stack.len(),
                        arity: result.is_some() as u32,
                        is_loop: false,
                    };
                    self.labels.push(l);
                    pc = if c != 0 {
                        pc + 1
                    } else if *else_ != 0 {
                        *else_ as usize + 1
                    } else {
                        *end as usize // jump to End, which pops the label
                    };
                }
                Instr::Else { end } => pc = *end as usize,
                Instr::End => {
                    self.labels.pop();
                    pc += 1;
                }
                Instr::Br(d) => pc = self.branch(*d),
                Instr::BrIf(d) => {
                    pc = if self.pop32() != 0 {
                        self.branch(*d)
                    } else {
                        pc + 1
                    }
                }
                Instr::BrTable(ls, d) => {
                    let i = self.pop32() as usize;
                    pc = self.branch(*ls.get(i).unwrap_or(d));
                }
                Instr::Return => pc = self.branch((self.labels.len() - 1 - lb) as u32),
                Instr::Call(f) => {
                    self.invoke(*f, depth + 1)?;
                    pc += 1;
                }
                Instr::CallIndirect(t) => {
                    let i = self.pop32() as usize;
                    let f = self
                        .table
                        .get(i)
                        .ok_or(Trap::UndefinedElement)?
                        .ok_or(Trap::UninitializedElement)?;
                    if m.types[m.func_types[f as usize] as usize] != m.types[*t as usize] {
                        return Err(Trap::IndirectCallTypeMismatch);
                    }
                    self.invoke(f, depth + 1)?;
                    pc += 1;
                }
                Instr::Drop => {
                    self.pop();
                    pc += 1;
                }
                Instr::Select => {
                    let c = self.pop32();
                    let b = self.pop();
                    let a = self.pop();
                    self.stack.push(if c != 0 { a } else { b });
                    pc += 1;
                }
                Instr::LocalGet(i) => {
                    self.stack.push(self.stack[base + *i as usize]);
                    pc += 1;
                }
                Instr::LocalSet(i) => {
                    let v = self.pop();
                    self.stack[base + *i as usize] = v;
                    pc += 1;
                }
                Instr::LocalTee(i) => {
                    self.stack[base + *i as usize] = *self.stack.last().unwrap();
                    pc += 1;
                }
                Instr::GlobalGet(i) => {
                    self.stack.push(self.globals[*i as usize]);
                    pc += 1;
                }
                Instr::GlobalSet(i) => {
                    self.globals[*i as usize] = self.pop();
                    pc += 1;
                }
                Instr::Load { op, offset, .. } => {
                    let (ty, size, signed) = load_info(*op).unwrap();
                    let a = self.pop32();
                    let ea = self.ea(a, *offset, size)?;
                    let mut buf = [0u8; 8];
                    buf[..size as usize].copy_from_slice(&self.mem[ea..ea + size as usize]);
                    let mut v = u64::from_le_bytes(buf);
                    if signed {
                        let sh = 64 - 8 * size;
                        v = (((v << sh) as i64) >> sh) as u64;
                    }
                    self.stack.push(if ty == ValType::I32 {
                        v as u32 as u64
                    } else {
                        v
                    });
                    pc += 1;
                }
                Instr::Store { op, offset, .. } => {
                    let (_, size) = store_info(*op).unwrap();
                    let v = self.pop();
                    let a = self.pop32();
                    let ea = self.ea(a, *offset, size)?;
                    self.mem[ea..ea + size as usize]
                        .copy_from_slice(&v.to_le_bytes()[..size as usize]);
                    pc += 1;
                }
                Instr::MemorySize => {
                    self.push32((self.mem.len() / PAGE) as u32);
                    pc += 1;
                }
                Instr::MemoryGrow => {
                    let n = self.pop32() as u64;
                    let old = (self.mem.len() / PAGE) as u64;
                    let limit = m
                        .mem
                        .and_then(|(_, max)| max)
                        .unwrap_or(MAX_PAGES)
                        .min(MAX_PAGES) as u64;
                    if old + n > limit {
                        self.push32(u32::MAX); // -1: growth failed, memory unchanged
                    } else {
                        self.mem.resize((old + n) as usize * PAGE, 0);
                        self.push32(old as u32);
                    }
                    pc += 1;
                }
                Instr::I32Const(v) => {
                    self.push32(*v as u32);
                    pc += 1;
                }
                Instr::I64Const(v) => {
                    self.stack.push(*v as u64);
                    pc += 1;
                }
                Instr::Num(op) => {
                    self.numeric(*op)?;
                    pc += 1;
                }
            }
        }
        // Results sit on top; slide them down over the locals and drop the frame.
        let start = self.stack.len() - nres;
        self.stack.copy_within(start.., base);
        self.stack.truncate(base + nres);
        self.labels.truncate(lb);
        Ok(())
    }
    fn numeric(&mut self, op: u8) -> Result<(), Trap> {
        match op {
            0x45 => {
                let a = self.pop32();
                self.push32((a == 0) as u32);
            }
            0x46..=0x4F => {
                let (b, a) = (self.pop32(), self.pop32());
                self.push32(cmp_result(op - 0x46, (a as i32).cmp(&(b as i32)), a.cmp(&b)) as u32);
            }
            0x50 => {
                let a = self.pop();
                self.push32((a == 0) as u32);
            }
            0x51..=0x5A => {
                let (b, a) = (self.pop(), self.pop());
                self.push32(cmp_result(op - 0x51, (a as i64).cmp(&(b as i64)), a.cmp(&b)) as u32);
            }
            0x67..=0x69 => {
                let a = self.pop32();
                self.push32(match op {
                    0x67 => a.leading_zeros(),
                    0x68 => a.trailing_zeros(),
                    _ => a.count_ones(),
                });
            }
            0x6A..=0x78 => {
                let (b, a) = (self.pop32(), self.pop32());
                let r = bin32(op, a, b)?;
                self.push32(r);
            }
            0x79..=0x7B => {
                let a = self.pop();
                self.stack.push(match op {
                    0x79 => a.leading_zeros(),
                    0x7A => a.trailing_zeros(),
                    _ => a.count_ones(),
                } as u64);
            }
            0x7C..=0x8A => {
                let (b, a) = (self.pop(), self.pop());
                let r = bin64(op, a, b)?;
                self.stack.push(r);
            }
            0xA7 => {
                let a = self.pop();
                self.push32(a as u32); // i32.wrap_i64
            }
            0xAC => {
                let a = self.pop32();
                self.stack.push(a as i32 as i64 as u64); // extend_s
            }
            _ => {
                let a = self.pop32();
                self.stack.push(a as u64); // extend_u
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rem_s_of_min_by_minus_one_is_zero_but_div_s_traps() {
        let (min, minus_one) = (i32::MIN as u32, -1i32 as u32);
        assert_eq!(bin32(0x6F, min, minus_one), Ok(0));
        assert_eq!(bin32(0x6D, min, minus_one), Err(Trap::IntOverflow));
    }

    #[test]
    fn shift_counts_are_taken_modulo_the_width() {
        assert_eq!(bin32(0x74, 1, 33), Ok(2), "i32.shl by 33 is a shift by 1");
        assert_eq!(bin64(0x86, 1, 65), Ok(2), "i64.shl by 65 is a shift by 1");
        assert_eq!(bin32(0x77, 0x8000_0000, 33), Ok(1), "i32.rotl by 33");
    }
}
