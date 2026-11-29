//! What a decoded module looks like: the instruction enum, functions, globals and the [`Module`] itself, plus three
//! small tables that say what each load, store and numeric opcode takes and gives. The validator and the interpreter
//! both read those tables, so they cannot disagree about an opcode.

use crate::types::{FuncType, ValType};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Instr {
    Unreachable,
    Nop,
    Block {
        result: Option<ValType>,
        end: u32,
    },
    Loop {
        result: Option<ValType>,
    },
    If {
        result: Option<ValType>,
        else_: u32,
        end: u32,
    },
    Else {
        end: u32,
    },
    End,
    Br(u32),
    BrIf(u32),
    BrTable(Vec<u32>, u32),
    Return,
    Call(u32),
    CallIndirect(u32),
    Drop,
    Select,
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(u32),
    GlobalSet(u32),
    Load {
        op: u8,
        align: u32,
        offset: u32,
    },
    Store {
        op: u8,
        align: u32,
        offset: u32,
    },
    MemorySize,
    MemoryGrow,
    I32Const(i32),
    I64Const(i64),
    Num(u8), // raw opcode of a numeric instruction
}

#[derive(Debug)]
pub(crate) struct Func {
    pub(crate) type_idx: u32,
    pub(crate) locals: Vec<ValType>,
    pub(crate) body: Vec<Instr>,
    pub(crate) offs: Vec<usize>, // byte offset of each instruction, for validation errors
}
#[derive(Debug)]
pub(crate) struct Global {
    pub(crate) ty: ValType,
    pub(crate) mutable: bool,
    pub(crate) init: u64,
}
#[derive(Debug, Default)]
pub struct Module {
    pub(crate) types: Vec<FuncType>,
    pub(crate) func_types: Vec<u32>,
    pub(crate) funcs: Vec<Func>,
    pub(crate) table: Option<(u32, Option<u32>)>,
    pub(crate) mem: Option<(u32, Option<u32>)>,
    pub(crate) globals: Vec<Global>,
    pub(crate) exports: Vec<(String, u8, u32)>,
    pub(crate) start: Option<u32>,
    pub(crate) elems: Vec<(u32, Vec<u32>)>,
    pub(crate) data: Vec<(u32, Vec<u8>)>,
}

/// (value type, byte size, sign-extending) for the supported loads.
pub(crate) fn load_info(op: u8) -> Option<(ValType, u32, bool)> {
    use ValType::*;
    Some(match op {
        0x28 => (I32, 4, false),
        0x29 => (I64, 8, false),
        0x2C => (I32, 1, true),
        0x2D => (I32, 1, false),
        0x2E => (I32, 2, true),
        0x2F => (I32, 2, false),
        0x30 => (I64, 1, true),
        0x31 => (I64, 1, false),
        0x32 => (I64, 2, true),
        0x33 => (I64, 2, false),
        0x34 => (I64, 4, true),
        0x35 => (I64, 4, false),
        _ => return None,
    })
}
pub(crate) fn store_info(op: u8) -> Option<(ValType, u32)> {
    use ValType::*;
    Some(match op {
        0x36 => (I32, 4),
        0x37 => (I64, 8),
        0x3A => (I32, 1),
        0x3B => (I32, 2),
        0x3C => (I64, 1),
        0x3D => (I64, 2),
        0x3E => (I64, 4),
        _ => return None,
    })
}
/// (input type, output type, arity) of a numeric opcode; None if unsupported.
pub(crate) fn num_sig(op: u8) -> Option<(ValType, ValType, usize)> {
    use ValType::*;
    Some(match op {
        0x45 | 0x67..=0x69 => (I32, I32, 1),
        0x46..=0x4F | 0x6A..=0x78 => (I32, I32, 2),
        0x50 => (I64, I32, 1),
        0x51..=0x5A => (I64, I32, 2),
        0x79..=0x7B => (I64, I64, 1),
        0x7C..=0x8A => (I64, I64, 2),
        0xA7 => (I64, I32, 1),
        0xAC | 0xAD => (I32, I64, 1),
        _ => return None,
    })
}
