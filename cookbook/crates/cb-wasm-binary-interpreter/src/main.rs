//! The demo: runs every check (the same ones `cargo test` runs) and prints what each one counted, then times the
//! recursive fib(27) on the interpreter.   Run: cargo run --release -p cb-wasm-binary-interpreter

use wasm_binary_interpreter::checks::{
    differential, fuzz, leb_tests, memory_and_table_tests, program_tests, trap_tests,
    validation_tests,
};
use wasm_binary_interpreter::corpus::modules::fib_rec_module;
use wasm_binary_interpreter::{Instance, Value, decode};

fn main() {
    let trips = leb_tests();
    println!(
        "LEB128: known vectors, over-long/over-large rejection, {trips} encode/decode round trips ok"
    );
    let cases = program_tests();
    println!(
        "programs: factorial (hand bytes == assembler), gcd, fib iterative+recursive match Rust ({cases} cases)"
    );
    trap_tests();
    println!(
        "traps: unreachable, div0 (4 ops), div_s overflow, memory OOB (+offset wrap), recursion, fuel, bad calls ok"
    );
    memory_and_table_tests();
    println!(
        "memory/data segments, sub-word loads, grow, globals + start, call_indirect, br_table ok"
    );
    let rejected = validation_tests();
    println!(
        "validation rejected {rejected} ill-typed modules with the expected diagnostics; polymorphic-stack cases accepted"
    );
    let (n, traps) = differential(1500, 0xC0FFEE);
    println!(
        "differential: {n} random i32/i64 expression evaluations agree with Rust ({traps} of them trap identically)"
    );
    assert!(n >= 3000 && traps > 0);
    let inputs = 20_000;
    let f = fuzz(inputs);
    println!(
        "fuzz: {inputs} inputs, no panic: {} decoded, {} valid, {} exports run ({} trapped or out of fuel)",
        f.decoded, f.valid, f.ran, f.traps
    );
    // Timing is machine-dependent: printed, never asserted.
    let m = decode(&fib_rec_module()).unwrap();
    let mut inst = Instance::new(&m).unwrap();
    inst.set_budget(u64::MAX);
    let t = std::time::Instant::now();
    let r = inst.call_export("fib", &[Value::I32(27)]);
    println!(
        "fib_rec(27) = {r:?} in {:?} ({} instructions executed)",
        t.elapsed(),
        u64::MAX - inst.fuel_left()
    );
}
