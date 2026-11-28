//! The instruction set of back end B: one `Vec<Op>` per function in a [`Proto`]. The closures and upvalues the VM
//! builds from them are values, so they live in `value.rs`.

use std::rc::Rc;

use crate::ast::BinOp;
use crate::value::Value;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    Const(usize),
    Nil,
    True,
    False,
    Pop,
    GetLocal(usize),
    SetLocal(usize),
    GetGlobal(usize),
    DefGlobal(usize),
    SetGlobal(usize),
    GetUpvalue(usize),
    SetUpvalue(usize),
    Bin(BinOp),
    Not,
    Neg,
    Jump(usize),
    JumpIfFalse(usize), // peeks the condition; the compiler emits the Pop on each path
    Loop(usize),        // absolute backwards jump
    Call(usize),
    Closure(usize),
    CloseUpvalue,
    Return,
}

/// A compiled function: code, per-instruction source lines (for traces), constants, nested prototypes, upvalue descriptors.
pub(crate) struct Proto {
    pub(crate) name: Rc<str>,
    pub(crate) arity: usize,
    pub(crate) code: Vec<Op>,
    pub(crate) lines: Vec<u32>,
    pub(crate) consts: Vec<Value>,
    pub(crate) protos: Vec<Rc<Proto>>,
    pub(crate) upvals: Vec<(bool, usize)>, // (captures a local of the enclosing function?, slot or upvalue index)
}
pub(crate) fn const_name(p: &Proto, i: usize) -> Rc<str> {
    match &p.consts[i] {
        Value::Str(s) => s.clone(),
        _ => Rc::from("?"),
    }
}
