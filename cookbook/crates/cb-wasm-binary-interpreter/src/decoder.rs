//! The decoder: bytes to a [`Module`].
//!
//! It checks the magic number and version, then reads the sections in order (type, function, table, memory, global,
//! export, start, element, code, data). Each function body is decoded once into a `Vec<Instr>`. Block, loop, if, else
//! and end are matched with a stack, and each `Block` and `If` stores the index of its `End` (and `Else`), so a branch
//! later is an index jump, not a scan. Decoding is total: every failure is an `Error { offset, msg }`.

use crate::MAX_LOCALS;
use crate::module::{Func, Global, Instr, Module, load_info, num_sig, store_info};
use crate::reader::Reader;
use crate::types::{Error, FuncType, Res, ValType};

fn block_type(r: &mut Reader) -> Res<Option<ValType>> {
    let b = r.u8()?;
    if b == 0x40 {
        return Ok(None);
    }
    match ValType::from_byte(b) {
        Some(t) => Ok(Some(t)),
        None => Err(Error {
            offset: r.pos - 1,
            msg: "unsupported block type".into(),
        }),
    }
}

/// Decode one function body (after its locals) into instructions, matching structured control flow.
fn decode_body(r: &mut Reader) -> Res<(Vec<Instr>, Vec<usize>)> {
    let (mut code, mut offs): (Vec<Instr>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut open: Vec<usize> = Vec::new(); // indexes of unmatched Block/Loop/If
    loop {
        let off = r.pos;
        let op = r.u8()?;
        let idx = code.len() as u32;
        let ins = match op {
            0x00 => Instr::Unreachable,
            0x01 => Instr::Nop,
            0x02..=0x04 => {
                let result = block_type(r)?;
                open.push(code.len());
                match op {
                    0x02 => Instr::Block { result, end: 0 },
                    0x03 => Instr::Loop { result },
                    _ => Instr::If {
                        result,
                        else_: 0,
                        end: 0,
                    },
                }
            }
            0x05 => {
                let ok = match open.last().map(|&i| &mut code[i]) {
                    Some(Instr::If { else_, .. }) if *else_ == 0 => {
                        *else_ = idx;
                        true
                    }
                    _ => false,
                };
                if !ok {
                    return Err(Error {
                        offset: off,
                        msg: "else without matching if".into(),
                    });
                }
                Instr::Else { end: 0 }
            }
            0x0B => match open.pop() {
                Some(i) => {
                    match &mut code[i] {
                        Instr::Block { end, .. } => *end = idx,
                        Instr::If { else_, end, .. } => {
                            *end = idx;
                            let e = *else_ as usize;
                            if e != 0 {
                                code[e] = Instr::Else { end: idx };
                            }
                        }
                        _ => {}
                    }
                    Instr::End
                }
                None => {
                    code.push(Instr::End); // the function's own end
                    offs.push(off);
                    return Ok((code, offs));
                }
            },
            0x0C => Instr::Br(r.u32()?),
            0x0D => Instr::BrIf(r.u32()?),
            0x0E => {
                let n = r.count()?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(r.u32()?);
                }
                Instr::BrTable(v, r.u32()?)
            }
            0x0F => Instr::Return,
            0x10 => Instr::Call(r.u32()?),
            0x11 => {
                let t = r.u32()?;
                if r.u8()? != 0 {
                    return r.err("call_indirect: only table 0 exists");
                }
                Instr::CallIndirect(t)
            }
            0x1A => Instr::Drop,
            0x1B => Instr::Select,
            0x20 => Instr::LocalGet(r.u32()?),
            0x21 => Instr::LocalSet(r.u32()?),
            0x22 => Instr::LocalTee(r.u32()?),
            0x23 => Instr::GlobalGet(r.u32()?),
            0x24 => Instr::GlobalSet(r.u32()?),
            _ if load_info(op).is_some() => Instr::Load {
                op,
                align: r.u32()?,
                offset: r.u32()?,
            },
            _ if store_info(op).is_some() => Instr::Store {
                op,
                align: r.u32()?,
                offset: r.u32()?,
            },
            0x3F | 0x40 => {
                if r.u8()? != 0 {
                    return r.err("memory index must be 0");
                }
                if op == 0x3F {
                    Instr::MemorySize
                } else {
                    Instr::MemoryGrow
                }
            }
            0x41 => Instr::I32Const(r.leb_s(32)? as i32),
            0x42 => Instr::I64Const(r.leb_s(64)?),
            _ if num_sig(op).is_some() => Instr::Num(op),
            _ => {
                return Err(Error {
                    offset: off,
                    msg: format!("unsupported opcode {op:#04x}"),
                });
            }
        };
        code.push(ins);
        offs.push(off);
    }
}

/// A constant expression: `i32.const v end` or `i64.const v end` of the expected type.
fn const_expr(r: &mut Reader, want: ValType) -> Res<u64> {
    let v = match (r.u8()?, want) {
        (0x41, ValType::I32) => r.leb_s(32)? as i32 as u32 as u64,
        (0x42, ValType::I64) => r.leb_s(64)? as u64,
        _ => return r.err("unsupported or mistyped constant expression"),
    };
    if r.u8()? != 0x0B {
        return r.err("constant expression must end with `end`");
    }
    Ok(v)
}

pub(crate) fn section(id: u8, s: &mut Reader, m: &mut Module) -> Res<()> {
    match id {
        1 => {
            for _ in 0..s.count()? {
                if s.u8()? != 0x60 {
                    return s.err("expected function type tag 0x60");
                }
                let mut ft = FuncType {
                    params: vec![],
                    results: vec![],
                };
                for _ in 0..s.count()? {
                    ft.params.push(s.valtype()?);
                }
                for _ in 0..s.count()? {
                    ft.results.push(s.valtype()?);
                }
                if ft.results.len() > 1 {
                    return s.err("multi-value results are not supported");
                }
                m.types.push(ft);
            }
        }
        2 => return s.err("imports are not supported"),
        3 => {
            for _ in 0..s.count()? {
                m.func_types.push(s.u32()?);
            }
        }
        4 => {
            let n = s.count()?;
            if n > 1 || (n == 1 && m.table.is_some()) {
                return s.err("at most one table");
            }
            if n == 1 {
                if s.u8()? != 0x70 {
                    return s.err("table element type must be funcref");
                }
                m.table = Some(s.limits()?);
            }
        }
        5 => {
            let n = s.count()?;
            if n > 1 {
                return s.err("at most one memory");
            }
            if n == 1 {
                m.mem = Some(s.limits()?);
            }
        }
        6 => {
            for _ in 0..s.count()? {
                let ty = s.valtype()?;
                let mutable = match s.u8()? {
                    0 => false,
                    1 => true,
                    _ => return s.err("bad mutability"),
                };
                let init = const_expr(s, ty)?;
                m.globals.push(Global { ty, mutable, init });
            }
        }
        7 => {
            for _ in 0..s.count()? {
                let name = s.name()?;
                let kind = s.u8()?;
                let idx = s.u32()?;
                m.exports.push((name, kind, idx));
            }
        }
        8 => m.start = Some(s.u32()?),
        9 => {
            for _ in 0..s.count()? {
                if s.u32()? != 0 {
                    return s.err("only active element segments for table 0");
                }
                let off = const_expr(s, ValType::I32)? as u32;
                let mut fs = Vec::new();
                for _ in 0..s.count()? {
                    fs.push(s.u32()?);
                }
                m.elems.push((off, fs));
            }
        }
        10 => {
            if s.count()? != m.func_types.len() {
                return s.err("function and code section lengths differ");
            }
            for i in 0..m.func_types.len() {
                let size = s.u32()? as usize;
                if size > s.left() {
                    return s.err("function body exceeds section");
                }
                let end = s.pos + size;
                let mut b = Reader {
                    b: &s.b[..end],
                    pos: s.pos,
                };
                let (mut locals, mut total) = (Vec::new(), 0u64);
                for _ in 0..b.count()? {
                    let n = b.u32()?;
                    let t = b.valtype()?;
                    total += n as u64;
                    if total > MAX_LOCALS {
                        return b.err("too many locals");
                    }
                    locals.extend(std::iter::repeat_n(t, n as usize));
                }
                let (body, offs) = decode_body(&mut b)?;
                if b.left() != 0 {
                    return b.err("bytes after function end");
                }
                s.pos = end;
                m.funcs.push(Func {
                    type_idx: m.func_types[i],
                    locals,
                    body,
                    offs,
                });
            }
        }
        11 => {
            for _ in 0..s.count()? {
                if s.u32()? != 0 {
                    return s.err("only active data segments for memory 0");
                }
                let off = const_expr(s, ValType::I32)? as u32;
                let n = s.count()?;
                m.data.push((off, s.bytes(n)?.to_vec()));
            }
        }
        _ => return s.err(format!("unsupported section id {id}")),
    }
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Res<Module> {
    if bytes.len() < 4 || &bytes[..4] != b"\0asm" {
        return Err(Error {
            offset: 0,
            msg: "bad magic".into(),
        });
    }
    if bytes.len() < 8 || bytes[4..8] != [1, 0, 0, 0] {
        return Err(Error {
            offset: 4,
            msg: "bad or truncated version".into(),
        });
    }
    let mut r = Reader { b: bytes, pos: 8 };
    let mut m = Module::default();
    let mut last = 0u8;
    while r.left() > 0 {
        let id = r.u8()?;
        let size = r.u32()? as usize;
        if size > r.left() {
            return r.err("section size exceeds module");
        }
        let end = r.pos + size;
        if id != 0 {
            if id <= last {
                return r.err("section out of order or duplicated");
            }
            last = id;
            let mut s = Reader {
                b: &bytes[..end],
                pos: r.pos,
            };
            section(id, &mut s, &mut m)?;
            if s.left() != 0 {
                return s.err("section size mismatch");
            }
        }
        r.pos = end; // custom sections are skipped
    }
    if m.funcs.len() != m.func_types.len() {
        return r.err("function section without code section");
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::modules::factorial_module;

    const HEADER: &[u8] = b"\0asm\x01\0\0\0";

    #[test]
    fn imports_are_refused_as_an_error_not_a_panic() {
        let bytes = [HEADER, &[0x02, 0x01, 0x00]].concat();
        assert_eq!(decode(&bytes).unwrap_err().msg, "imports are not supported");
    }

    #[test]
    fn a_section_may_appear_only_once() {
        let bytes = [HEADER, &[0x01, 0x01, 0x00, 0x01, 0x01, 0x00]].concat();
        assert_eq!(
            decode(&bytes).unwrap_err().msg,
            "section out of order or duplicated"
        );
    }

    #[test]
    fn an_if_stores_the_index_of_its_else_and_its_end() {
        let m = decode(&factorial_module()).unwrap();
        let body = &m.funcs[0].body;
        let (else_, end) = body
            .iter()
            .find_map(|i| match i {
                Instr::If { else_, end, .. } => Some((*else_ as usize, *end as usize)),
                _ => None,
            })
            .expect("factorial has an if");
        assert!(matches!(body[else_], Instr::Else { .. }));
        assert_eq!(body[end], Instr::End);
    }
}
