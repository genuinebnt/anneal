//! The modules the checks run: factorial and gcd (also written out byte by byte, to compare with the assembler),
//! iterative and recursive fib, a module of traps, one that uses memory and data segments, and one with a table for
//! `call_indirect`.

use crate::assembler::{
    Asm, I32, I32_ADD, I32_DIV_S, I32_DIV_U, I32_EQZ, I32_LT_S, I32_REM_S, I32_REM_U, I32_ROTL,
    I32_SHL, I32_SUB, I64, I64_ADD, I64_DIV_S, I64_EQZ, I64_MUL, I64_SUB, ModuleBuilder, VOID,
};
use crate::decoder::decode;
use crate::instance::Instance;
use crate::types::{Trap, Value};
use crate::validator::validate;

/// factorial, recursive: (func (param i64) (result i64) ...), built with the assembler.
pub fn factorial_module() -> Vec<u8> {
    let mut a = Asm::default();
    a.local_get(0).op(I64_EQZ).if_(I64).i64c(1).else_();
    a.local_get(0)
        .local_get(0)
        .i64c(1)
        .op(I64_SUB)
        .call(0)
        .op(I64_MUL)
        .end();
    let mut mb = ModuleBuilder::default();
    let f = mb.func(&[I64], &[I64], &[], &a);
    mb.export("fac", f);
    mb.build()
}

/// The same factorial assembled BY HAND, byte by byte, with the meaning of each group in the comments.
pub const FACTORIAL_WASM: [u8; 54] = [
    0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic, version 1
    0x01, 0x06, 0x01, 0x60, 0x01, 0x7E, 0x01, 0x7E, // type section: (i64) -> i64
    0x03, 0x02, 0x01, 0x00, // function section: one function of type 0
    0x07, 0x07, 0x01, 0x03, b'f', b'a', b'c', 0x00, 0x00, // export "fac" = func 0
    0x0A, 0x17, 0x01, 0x15, 0x00, // code section: 1 body of 21 bytes, 0 local groups
    0x20, 0x00, 0x50, // local.get 0; i64.eqz
    0x04, 0x7E, 0x42, 0x01, // if (result i64) i64.const 1
    0x05, 0x20, 0x00, 0x20, 0x00, 0x42, 0x01,
    0x7D, // else local.get 0; local.get 0; i64.const 1; i64.sub
    0x10, 0x00, 0x7E, 0x0B, 0x0B, // call 0; i64.mul; end(if); end(func)
];

/// gcd by the Euclidean algorithm with a block/loop, written by hand as bytes.
pub const GCD_WASM: [u8; 62] = [
    0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // header
    0x01, 0x07, 0x01, 0x60, 0x02, 0x7F, 0x7F, 0x01, 0x7F, // type: (i32, i32) -> i32
    0x03, 0x02, 0x01, 0x00, // function section
    0x07, 0x07, 0x01, 0x03, b'g', b'c', b'd', 0x00, 0x00, // export "gcd"
    0x0A, 0x1E, 0x01, 0x1C, 0x00, // code section, body of 28 bytes, no locals
    0x02, 0x40, 0x03, 0x40, // block; loop
    0x20, 0x01, 0x45, 0x0D, 0x01, // local.get 1; i32.eqz; br_if 1 (exit block)
    0x20, 0x01, 0x20, 0x00, 0x20, 0x01, 0x70, // push b; push a % b (a, b, then rem_u)
    0x21, 0x01, 0x21, 0x00, // local.set 1 (b = a % b); local.set 0 (a = old b)
    0x0C, 0x00, 0x0B, 0x0B, // br 0 (loop again); end; end
    0x20, 0x00, 0x0B, // local.get 0; end
];

/// fib iterative (i64): locals a, b; loop (a, b) = (b, a + b) n times.
pub fn fib_iter_module() -> Vec<u8> {
    let mut a = Asm::default();
    a.i64c(1).local_set(2);
    a.block(VOID).loop_(VOID);
    a.local_get(0).op(I64_EQZ).br_if(1);
    a.local_get(2)
        .local_get(1)
        .local_get(2)
        .op(I64_ADD)
        .local_set(2)
        .local_set(1);
    a.local_get(0)
        .i64c(1)
        .op(I64_SUB)
        .local_set(0)
        .br(0)
        .end()
        .end();
    a.local_get(1);
    let mut mb = ModuleBuilder::default();
    let f = mb.func(&[I64], &[I64], &[I64, I64], &a);
    mb.export("fib", f);
    mb.build()
}

/// fib recursive (i32): the call-heavy case.
pub fn fib_rec_module() -> Vec<u8> {
    let mut a = Asm::default();
    a.local_get(0)
        .i32c(2)
        .op(I32_LT_S)
        .if_(I32)
        .local_get(0)
        .else_();
    a.local_get(0)
        .i32c(1)
        .op(I32_SUB)
        .call(0)
        .local_get(0)
        .i32c(2)
        .op(I32_SUB)
        .call(0)
        .op(I32_ADD)
        .end();
    let mut mb = ModuleBuilder::default();
    let f = mb.func(&[I32], &[I32], &[], &a);
    mb.export("fib", f);
    mb.build()
}

/// A module that exercises every trap kind through one export each.
pub fn trap_module() -> Vec<u8> {
    let mut mb = ModuleBuilder::default();
    mb.mem = Some((1, Some(2)));
    let bin = |op: u8| {
        let mut a = Asm::default();
        a.local_get(0).local_get(1).op(op);
        a
    };
    for (name, op) in [
        ("div_s", I32_DIV_S),
        ("div_u", I32_DIV_U),
        ("rem_s", I32_REM_S),
        ("rem_u", I32_REM_U),
        ("shl", I32_SHL),
        ("rotl", I32_ROTL),
    ] {
        let f = mb.func(&[I32, I32], &[I32], &[], &bin(op));
        mb.export(name, f);
    }
    let f = mb.func(&[I64, I64], &[I64], &[], &{
        let mut a = Asm::default();
        a.local_get(0).local_get(1).op(I64_DIV_S);
        a
    });
    mb.export("div_s64", f);
    let mut a = Asm::default();
    a.op(0x00); // unreachable
    let f = mb.func(&[], &[], &[], &a);
    mb.export("unreachable", f);
    let mut a = Asm::default();
    a.local_get(0).mem(0x28, 2, 16); // i32.load offset=16
    let f = mb.func(&[I32], &[I32], &[], &a);
    mb.export("load", f);
    let mut a = Asm::default();
    a.local_get(0).i32c(7).mem(0x36, 2, 0); // i32.store
    let f = mb.func(&[I32], &[], &[], &a);
    mb.export("store", f);
    let mut a = Asm::default();
    a.loop_(VOID).br(0).end();
    let f = mb.func(&[], &[], &[], &a);
    mb.export("spin", f);
    let mut a = Asm::default();
    a.call(mb.next_func());
    let f = mb.func(&[], &[], &[], &a);
    mb.export("recurse", f);
    let mut a = Asm::default();
    a.local_get(0).op(0x40).op(0); // memory.grow
    let f = mb.func(&[I32], &[I32], &[], &a);
    mb.export("grow", f);
    mb.build()
}

/// Memory with data segments, signed/unsigned sub-word loads and a byte-sum loop.
pub fn memory_module() -> Vec<u8> {
    let mut mb = ModuleBuilder::default();
    mb.mem = Some((1, Some(2)));
    mb.data.push((16, b"Hello, Wasm!".to_vec()));
    mb.data.push((100, vec![0xFE, 0xFF, 0xFF, 0xFF]));
    let load = |op| {
        let mut a = Asm::default();
        a.local_get(0).mem(op, 0, 0);
        a
    };
    let f = mb.func(&[I32], &[I32], &[], &load(0x2C));
    mb.export("load8_s", f);
    let f = mb.func(&[I32], &[I32], &[], &load(0x2D));
    mb.export("load8_u", f);
    let f = mb.func(&[I32], &[I32], &[], &load(0x2E));
    mb.export("load16_s", f);
    let mut a = Asm::default();
    a.local_get(0)
        .local_get(1)
        .mem(0x37, 3, 0)
        .local_get(0)
        .mem(0x29, 3, 0); // i64.store; i64.load
    let f = mb.func(&[I32, I64], &[I64], &[], &a);
    mb.export("roundtrip", f);
    // sum(ptr, len): bytes added with a loop; locals: acc
    let mut a = Asm::default();
    a.block(VOID).loop_(VOID);
    a.local_get(1).op(I32_EQZ).br_if(1);
    a.local_get(2)
        .local_get(0)
        .mem(0x2D, 0, 0)
        .op(I32_ADD)
        .local_set(2);
    a.local_get(0).i32c(1).op(I32_ADD).local_set(0);
    a.local_get(1)
        .i32c(1)
        .op(I32_SUB)
        .local_set(1)
        .br(0)
        .end()
        .end();
    a.local_get(2);
    let f = mb.func(&[I32, I32], &[I32], &[I32], &a);
    mb.export("sum", f);
    let mut a = Asm::default();
    a.op(0x3F).op(0); // memory.size
    let f = mb.func(&[], &[I32], &[], &a);
    mb.export("size", f);
    let mut a = Asm::default();
    a.local_get(0).op(0x40).op(0);
    let f = mb.func(&[I32], &[I32], &[], &a);
    mb.export("grow", f);
    let mut a = Asm::default();
    a.i64c(i64::MIN).i64c(-1).op(0x81); // i64.rem_s MIN % -1 = 0 (no trap)
    let f = mb.func(&[], &[I64], &[], &a);
    mb.export("rem_min", f);
    mb.build()
}

/// Globals, a start function, a function table and call_indirect.
pub fn table_module() -> Vec<u8> {
    let mut mb = ModuleBuilder::default();
    mb.table = Some(4);
    mb.globals.push((I32, true, 10));
    let t_unary = mb.type_(&[I32], &[I32]);
    let mut a = Asm::default();
    a.local_get(0).i32c(2).op(0x6C);
    let double = mb.func(&[I32], &[I32], &[], &a);
    let mut a = Asm::default();
    a.local_get(0).i32c(3).op(0x6C);
    let triple = mb.func(&[I32], &[I32], &[], &a);
    let mut a = Asm::default();
    a.i32c(7);
    let seven = mb.func(&[], &[I32], &[], &a);
    mb.elems.push((0, vec![double, triple, seven]));
    let mut a = Asm::default();
    a.local_get(1).local_get(0).call_indirect(t_unary);
    let f = mb.func(&[I32, I32], &[I32], &[], &a);
    mb.export("call_ind", f);
    // start: global += 5 ; bump(): global += 1 and return it
    let mut a = Asm::default();
    a.global_get(0).i32c(5).op(I32_ADD).global_set(0);
    let start = mb.func(&[], &[], &[], &a);
    mb.start = Some(start);
    let mut a = Asm::default();
    a.global_get(0)
        .i32c(1)
        .op(I32_ADD)
        .global_set(0)
        .global_get(0);
    let f = mb.func(&[], &[I32], &[], &a);
    mb.export("bump", f);
    // br_table dispatch: 0 -> 100, 1 -> 200, else -> 300
    let mut a = Asm::default();
    a.block(VOID)
        .block(VOID)
        .block(VOID)
        .local_get(0)
        .br_table(&[0, 1], 2)
        .end();
    a.i32c(100).op(0x0F).end();
    a.i32c(200).op(0x0F).end();
    a.i32c(300);
    let f = mb.func(&[I32], &[I32], &[], &a);
    mb.export("dispatch", f);
    mb.build()
}

pub fn run(bytes: &[u8], name: &str, args: &[Value]) -> Result<Vec<Value>, Trap> {
    let m = decode(bytes).expect("decode");
    validate(&m).expect("validate");
    Instance::new(&m)?.call_export(name, args)
}
