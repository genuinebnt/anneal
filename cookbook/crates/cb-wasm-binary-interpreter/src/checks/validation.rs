//! Checks on modules that must be refused: ill-typed bodies with the exact diagnostic, polymorphic-stack cases that
//! must be accepted, and decode errors that carry the right offset.

use crate::assembler::{Asm, I32, I32_ADD, ModuleBuilder, VOID};
use crate::corpus::modules::factorial_module;
use crate::decoder::decode;
use crate::types::Error;
use crate::validator::validate;

/// Returns the number of ill-typed modules rejected with the expected diagnostic.
pub fn validation_tests() -> usize {
    // each case: function params/results/locals, body, expected error substring
    type Case = (
        &'static str,
        &'static [u8],
        &'static [u8],
        Box<dyn Fn(&mut Asm) -> &mut Asm>,
        &'static str,
    );
    let cases: Vec<Case> = vec![
        (
            "i64 where i32 result expected",
            &[],
            &[I32],
            Box::new(|a: &mut Asm| a.i64c(1)),
            "type mismatch",
        ),
        (
            "add on an empty stack",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.op(I32_ADD)),
            "underflow",
        ),
        (
            "missing result",
            &[],
            &[I32],
            Box::new(|a: &mut Asm| a),
            "underflow",
        ),
        (
            "leftover value",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.i32c(1)),
            "values remaining",
        ),
        (
            "branch to unknown label",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.br(5)),
            "unknown label",
        ),
        (
            "unknown local",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.local_get(3).op(0x1A)),
            "unknown local",
        ),
        (
            "if with result and no else",
            &[],
            &[I32],
            Box::new(|a: &mut Asm| a.i32c(1).if_(I32).i32c(2).end()),
            "requires an else",
        ),
        (
            "block result of wrong type",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.block(I32).i64c(1).end().op(0x1A)),
            "type mismatch",
        ),
        (
            "call of unknown function",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.call(9)),
            "unknown function",
        ),
        (
            "load without memory",
            &[],
            &[I32],
            Box::new(|a: &mut Asm| a.i32c(0).mem(0x28, 2, 0)),
            "without a memory",
        ),
        (
            "call_indirect without table",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.i32c(0).call_indirect(0)),
            "without a table",
        ),
        (
            "br_table with differing types",
            &[],
            &[],
            Box::new(|a: &mut Asm| {
                a.block(I32)
                    .block(VOID)
                    .i32c(0)
                    .br_table(&[0], 1)
                    .end()
                    .i32c(0)
                    .end()
                    .op(0x1A)
            }),
            "different types",
        ),
        (
            "select on mixed types",
            &[],
            &[],
            Box::new(|a: &mut Asm| a.i32c(1).i64c(2).i32c(0).op(0x1B).op(0x1A)),
            "type mismatch",
        ),
    ];
    let mut rejected = 0;
    for (name, p, r, body, want) in &cases {
        let mut a = Asm::default();
        body(&mut a);
        let mut mb = ModuleBuilder::default();
        mb.func(p, r, &[], &a);
        let m = decode(&mb.build()).unwrap_or_else(|e| panic!("{name}: should decode: {e:?}"));
        let err = validate(&m).expect_err(name);
        assert!(err.msg.contains(want), "{name}: got {err:?}");
        rejected += 1;
    }
    // module-level checks
    let mut mb = ModuleBuilder::default();
    mb.mem = Some((1, None));
    mb.globals.push((I32, false, 0));
    mb.func(&[], &[], &[], Asm::default().i32c(1).global_set(0));
    assert!(
        validate(&decode(&mb.build()).unwrap())
            .unwrap_err()
            .msg
            .contains("immutable")
    );
    let mut mb = ModuleBuilder::default();
    mb.mem = Some((1, None));
    mb.func(&[], &[I32], &[], Asm::default().i32c(0).mem(0x28, 3, 0)); // align 8 on a 4-byte load
    assert!(
        validate(&decode(&mb.build()).unwrap())
            .unwrap_err()
            .msg
            .contains("alignment")
    );
    let mut mb = ModuleBuilder::default();
    let f = mb.func(&[I32], &[], &[], &Asm::default());
    mb.start = Some(f);
    assert!(
        validate(&decode(&mb.build()).unwrap())
            .unwrap_err()
            .msg
            .contains("start function")
    );
    let mut mb = ModuleBuilder::default();
    mb.exports.push(("x".into(), 0, 7));
    assert!(
        validate(&decode(&mb.build()).unwrap())
            .unwrap_err()
            .msg
            .contains("export")
    );
    rejected += 4;
    // valid despite looking odd: code after `unreachable`/`br` is type-checked polymorphically
    for (r, body) in [
        (I32, vec![0x00u8]),
        (I32, vec![0x00, I32_ADD]),
        (I32, vec![0x41, 0x05, 0x0C, 0x00, 0x6A]),
    ] {
        let mut mb = ModuleBuilder::default();
        mb.func(&[], &[r], &[], &Asm(body));
        let m = decode(&mb.build()).unwrap();
        validate(&m).expect("polymorphic stack after unreachable code is valid");
    }
    // decode-level errors carry offsets
    assert_eq!(
        decode(b"\x01asm\x01\0\0\0").unwrap_err(),
        Error {
            offset: 0,
            msg: "bad magic".into()
        }
    );
    assert_eq!(decode(b"\0asm\x02\0\0\0").unwrap_err().offset, 4);
    let bytes = factorial_module();
    for cut in 0..bytes.len() {
        if let Err(e) = decode(&bytes[..cut]) {
            assert!(
                e.offset <= cut,
                "error offset {} beyond input of {cut} bytes",
                e.offset
            );
        }
    }
    rejected
}
