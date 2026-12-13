//! Checks on modules that should work: LEB128 vectors and round trips, real programs against Rust, every trap, and
//! memory, data segments, globals, the start function and tables.

use crate::assembler::{sleb, uleb};
use crate::corpus::Rng;
use crate::corpus::modules::{
    FACTORIAL_WASM, GCD_WASM, factorial_module, fib_iter_module, fib_rec_module, memory_module,
    run, table_module, trap_module,
};
use crate::decoder::decode;
use crate::instance::Instance;
use crate::reader::Reader;
use crate::types::{Trap, Value};
use crate::validator::validate;

/// Returns the number of encode/decode round trips.
pub fn leb_tests() -> usize {
    let mut r = Reader::new(&[0xE5, 0x8E, 0x26]);
    assert_eq!(r.leb_u(32), Ok(624485)); // the classic example from the LEB128 article
    let mut r = Reader::new(&[0xC0, 0xBB, 0x78]);
    assert_eq!(r.leb_s(32), Ok(-123456));
    let overlong = Reader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]).leb_u(32);
    assert!(overlong.is_err(), "6-byte u32 is rejected");
    assert!(
        Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F])
            .leb_u(32)
            .is_err(),
        "5th byte sets bits beyond 32"
    );
    assert_eq!(
        Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).leb_u(32),
        Ok(u32::MAX as u64)
    );
    assert!(Reader::new(&[0x80]).leb_u(32).is_err(), "truncated");
    assert_eq!(
        Reader::new(&[0x80]).leb_u(32).unwrap_err().offset,
        1,
        "error carries the byte offset"
    );
    assert_eq!(Reader::new(&[0x7F]).leb_s(32), Ok(-1));
    assert!(
        Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x4F])
            .leb_s(32)
            .is_err(),
        "bad sign extension in last byte"
    );
    let mut rng = Rng(99);
    let mut trips = 0;
    for _ in 0..5000 {
        let (u, s32, s64) = (
            rng.next() >> rng.below(64),
            rng.next() as i32 >> rng.below(31),
            rng.next() as i64 >> rng.below(63),
        );
        let mut b = Vec::new();
        uleb(&mut b, u);
        assert_eq!(Reader::new(&b).leb_u(64), Ok(u));
        b.clear();
        sleb(&mut b, s32 as i64);
        assert_eq!(Reader::new(&b).leb_s(32), Ok(s32 as i64));
        b.clear();
        sleb(&mut b, s64);
        assert_eq!(Reader::new(&b).leb_s(64), Ok(s64));
        trips += 3;
    }
    trips
}

pub(crate) fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Returns the number of calls compared with Rust.
pub fn program_tests() -> usize {
    assert_eq!(
        factorial_module(),
        FACTORIAL_WASM,
        "assembler output equals the hand-assembled bytes"
    );
    let mut cases = 0;
    let m = decode(&FACTORIAL_WASM).unwrap();
    validate(&m).unwrap();
    let mut inst = Instance::new(&m).unwrap();
    for n in 0..=25i64 {
        let want = (1..=n as u64).fold(1u64, |a, b| a.wrapping_mul(b)) as i64; // wraps past 20!, like i64.mul
        assert_eq!(
            inst.call_export("fac", &[Value::I64(n)]),
            Ok(vec![Value::I64(want)])
        );
        cases += 1;
    }
    let g = decode(&GCD_WASM).unwrap();
    validate(&g).unwrap();
    let mut gi = Instance::new(&g).unwrap();
    let mut rng = Rng(5);
    for _ in 0..500 {
        let (a, b) = (
            rng.next() as u32 >> rng.below(30),
            rng.next() as u32 >> rng.below(30),
        );
        assert_eq!(
            gi.call_export("gcd", &[Value::I32(a as i32), Value::I32(b as i32)]),
            Ok(vec![Value::I32(gcd(a, b) as i32)])
        );
        cases += 1;
    }
    let fib = |n: u64| {
        (0..n)
            .fold((0u64, 1u64), |(a, b), _| (b, a.wrapping_add(b)))
            .0
    };
    for n in 0..=90i64 {
        assert_eq!(
            run(&fib_iter_module(), "fib", &[Value::I64(n)]),
            Ok(vec![Value::I64(fib(n as u64) as i64)])
        );
        cases += 1;
    }
    let bytes = fib_rec_module();
    let m = decode(&bytes).unwrap();
    validate(&m).unwrap();
    let mut inst = Instance::new(&m).unwrap();
    for n in 0..=22i32 {
        assert_eq!(
            inst.call_export("fib", &[Value::I32(n)]),
            Ok(vec![Value::I32(fib(n as u64) as i32)])
        );
        cases += 1;
    }
    cases
}

pub fn trap_tests() {
    let bytes = trap_module();
    let m = decode(&bytes).unwrap();
    validate(&m).unwrap();
    let mut i = Instance::new(&m).unwrap();
    let i32s = |a: i32, b: i32| [Value::I32(a), Value::I32(b)];
    let ok = |v: i32| Ok(vec![Value::I32(v)]);
    assert_eq!(i.call_export("unreachable", &[]), Err(Trap::Unreachable));
    assert_eq!(i.call_export("div_s", &i32s(7, 0)), Err(Trap::DivByZero));
    assert_eq!(i.call_export("div_u", &i32s(7, 0)), Err(Trap::DivByZero));
    assert_eq!(i.call_export("rem_s", &i32s(7, 0)), Err(Trap::DivByZero));
    assert_eq!(i.call_export("rem_u", &i32s(7, 0)), Err(Trap::DivByZero));
    assert_eq!(
        i.call_export("div_s", &i32s(i32::MIN, -1)),
        Err(Trap::IntOverflow)
    );
    assert_eq!(
        i.call_export("div_s64", &[Value::I64(i64::MIN), Value::I64(-1)]),
        Err(Trap::IntOverflow)
    );
    assert_eq!(
        i.call_export("div_s64", &[Value::I64(1), Value::I64(0)]),
        Err(Trap::DivByZero)
    );
    assert_eq!(
        i.call_export("rem_s", &i32s(i32::MIN, -1)),
        ok(0),
        "rem_s(MIN, -1) is 0, not a trap"
    );
    assert_eq!(
        i.call_export("div_s", &i32s(-7, 2)),
        ok(-3),
        "division truncates toward zero"
    );
    assert_eq!(i.call_export("rem_s", &i32s(-7, 2)), ok(-1));
    assert_eq!(i.call_export("div_u", &i32s(-1, 2)), ok(0x7FFF_FFFF));
    assert_eq!(
        i.call_export("shl", &i32s(1, 33)),
        ok(2),
        "shift count is taken mod 32"
    );
    assert_eq!(i.call_export("shl", &i32s(1, 32)), ok(1));
    assert_eq!(
        i.call_export("rotl", &i32s(0x8000_0001u32 as i32, 1)),
        ok(3)
    );
    // memory: 1 page = 65536 bytes; load has offset 16
    assert_eq!(i.call_export("load", &[Value::I32(65536 - 16 - 4)]), ok(0));
    assert_eq!(
        i.call_export("load", &[Value::I32(65536 - 16 - 3)]),
        Err(Trap::OutOfBoundsMemory)
    );
    assert_eq!(
        i.call_export("load", &[Value::I32(-1)]),
        Err(Trap::OutOfBoundsMemory),
        "addr + offset must not wrap at 2^32"
    );
    assert_eq!(
        i.call_export("store", &[Value::I32(65533)]),
        Err(Trap::OutOfBoundsMemory)
    );
    assert_eq!(i.call_export("store", &[Value::I32(65532)]), Ok(vec![]));
    assert_eq!(i.call_export("grow", &[Value::I32(1)]), ok(1));
    assert_eq!(
        i.call_export("grow", &[Value::I32(1)]),
        ok(-1),
        "max is 2 pages: grow fails with -1"
    );
    assert_eq!(i.call_export("recurse", &[]), Err(Trap::CallStackExhausted));
    i.budget = 50_000;
    assert_eq!(
        i.call_export("spin", &[]),
        Err(Trap::OutOfFuel),
        "fuel stops an infinite loop"
    );
    assert_eq!(i.call_export("nope", &[]), Err(Trap::NoSuchExport));
    assert_eq!(
        i.call_export("div_s", &[Value::I32(1)]),
        Err(Trap::BadArguments)
    );
    assert_eq!(
        i.call_export("div_s", &[Value::I64(1), Value::I64(1)]),
        Err(Trap::BadArguments)
    );
}

pub fn memory_and_table_tests() {
    let bytes = memory_module();
    let m = decode(&bytes).unwrap();
    validate(&m).unwrap();
    let mut i = Instance::new(&m).unwrap();
    let ok = |v: i32| Ok(vec![Value::I32(v)]);
    assert_eq!(i.call_export("load8_u", &[Value::I32(16)]), ok(b'H' as i32));
    assert_eq!(i.call_export("load8_s", &[Value::I32(100)]), ok(-2));
    assert_eq!(i.call_export("load8_u", &[Value::I32(100)]), ok(254));
    assert_eq!(
        i.call_export("load16_s", &[Value::I32(100)]),
        ok(-2),
        "16-bit sign extension of 0xFFFE"
    );
    let want: i32 = b"Hello, Wasm!".iter().map(|&b| b as i32).sum();
    assert_eq!(
        i.call_export("sum", &[Value::I32(16), Value::I32(12)]),
        ok(want)
    );
    assert_eq!(
        i.call_export(
            "roundtrip",
            &[Value::I32(4096), Value::I64(-0x1234_5678_9ABC)]
        ),
        Ok(vec![Value::I64(-0x1234_5678_9ABC)])
    );
    assert_eq!(i.call_export("size", &[]), ok(1));
    assert_eq!(i.call_export("grow", &[Value::I32(1)]), ok(1));
    assert_eq!(i.call_export("size", &[]), ok(2));
    assert_eq!(
        i.call_export("load8_u", &[Value::I32(70000)]),
        ok(0),
        "grown memory is zeroed and usable"
    );
    assert_eq!(i.call_export("rem_min", &[]), Ok(vec![Value::I64(0)]));

    let bytes = table_module();
    let m = decode(&bytes).unwrap();
    validate(&m).unwrap();
    let mut t = Instance::new(&m).unwrap();
    assert_eq!(
        t.call_export("bump", &[]),
        ok(16),
        "start ran (10 + 5), then bump adds 1"
    );
    assert_eq!(
        t.call_export("call_ind", &[Value::I32(0), Value::I32(21)]),
        ok(42)
    );
    assert_eq!(
        t.call_export("call_ind", &[Value::I32(1), Value::I32(21)]),
        ok(63)
    );
    assert_eq!(
        t.call_export("call_ind", &[Value::I32(2), Value::I32(21)]),
        Err(Trap::IndirectCallTypeMismatch)
    );
    assert_eq!(
        t.call_export("call_ind", &[Value::I32(3), Value::I32(21)]),
        Err(Trap::UninitializedElement)
    );
    assert_eq!(
        t.call_export("call_ind", &[Value::I32(4), Value::I32(21)]),
        Err(Trap::UndefinedElement)
    );
    for (sel, want) in [(0, 100), (1, 200), (2, 300), (99, 300)] {
        assert_eq!(
            t.call_export("dispatch", &[Value::I32(sel)]),
            ok(want),
            "br_table {sel}"
        );
    }
}
