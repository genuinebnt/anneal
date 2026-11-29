//! The public API, used the way a host program would use an engine: decode untrusted bytes, validate them,
//! instantiate, call an export, and meter it with fuel.

use wasm_binary_interpreter::corpus::modules::{FACTORIAL_WASM, fib_rec_module, run, trap_module};
use wasm_binary_interpreter::{Instance, Trap, Value, decode, validate};

#[test]
fn decode_validate_instantiate_call() {
    let m = decode(&FACTORIAL_WASM).expect("the hand-written factorial decodes");
    validate(&m).expect("and validates");
    let mut inst = Instance::new(&m).unwrap();
    assert_eq!(
        inst.call_export("fac", &[Value::I64(10)]),
        Ok(vec![Value::I64(3_628_800)])
    );
}

#[test]
fn bad_bytes_are_an_error_with_an_offset() {
    let e = decode(b"\0asm\x02\0\0\0").unwrap_err();
    assert_eq!(e.offset(), 4, "the version starts at byte 4");
    let e = decode(b"not wasm").unwrap_err();
    assert_eq!((e.offset(), e.message()), (0, "bad magic"));
}

#[test]
fn wrong_arguments_and_missing_exports_are_traps() {
    let m = decode(&FACTORIAL_WASM).unwrap();
    let mut inst = Instance::new(&m).unwrap();
    assert_eq!(
        inst.call_export("fac", &[Value::I32(3)]),
        Err(Trap::BadArguments)
    );
    assert_eq!(inst.call_export("fac", &[]), Err(Trap::BadArguments));
    assert_eq!(run(&trap_module(), "missing", &[]), Err(Trap::NoSuchExport));
}

#[test]
fn fuel_meters_every_instruction() {
    let m = decode(&fib_rec_module()).unwrap();
    let mut inst = Instance::new(&m).unwrap();
    inst.set_budget(100);
    assert_eq!(
        inst.call_export("fib", &[Value::I32(20)]),
        Err(Trap::OutOfFuel)
    );
    inst.set_budget(u64::MAX);
    assert_eq!(
        inst.call_export("fib", &[Value::I32(10)]),
        Ok(vec![Value::I32(55)])
    );
    assert!(
        u64::MAX - inst.fuel_left() > 100,
        "fib(10) runs more than 100 instructions"
    );
}
