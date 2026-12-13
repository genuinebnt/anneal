//! RECIPE 421 (compilers_runtimes): WebAssembly (MVP subset) binary decoder + validator + interpreter, with an assembler.
//! LEVEL: advanced
//! Use in: plugin sandboxes, edge/serverless runtimes, smart contracts, browsers, portable bytecode targets.   Run: cargo run --release -p cb-wasm-binary-interpreter
//!
//! WHAT: the full pipeline a WebAssembly engine runs on untrusted bytes: DECODE (magic/version, sections type,
//! function, table, memory, global, export, start, element, code, data; LEB128 integers), VALIDATE (a type check
//! of the operand stack per instruction and of structured control flow), INSTANTIATE (globals, memory, table,
//! data and element segments, start function) and EXECUTE. Value types are i32 and i64 (floats are left out;
//! the structure would not change). A small ASSEMBLER (`Asm` + `ModuleBuilder`) builds binaries so tests can
//! create modules, and two modules are also written out BY HAND as byte arrays and compared with the builder.
//!
//! HOW: (1) LEB128: 7 bits per byte, high bit = continue. We cap the byte count by the integer width and reject
//! non-canonical final bytes, so decoding is total: every failure is an `Error { offset, msg }`, never a panic.
//! Vector lengths are checked against remaining bytes before anything is allocated (no allocation bombs).
//! (2) Function bodies are decoded once into `Vec<Instr>`; block/loop/if/else/end are matched with a stack and
//! each `Block`/`If` stores the index of its `End` (and `Else`), so a branch is an index jump, not a scan.
//! (3) Validation follows the spec's algorithm: an operand stack of `Option<ValType>` (None = "unknown",
//! produced after `unreachable`/`br`, which makes the stack polymorphic) plus a control-frame stack that records
//! the height at entry; `end` must leave exactly the block result above that height.
//! (4) The interpreter keeps ONE u64 value stack: callee locals are the top of the caller's stack (arguments
//! become locals, zero-filled extra locals follow), and a label stack records, per block, the continuation
//! pc, stack height and branch arity. `br n` copies the label's arity values down to its height, pops labels
//! and jumps. Traps are a `Result` error: div by zero, `i32::MIN / -1`, out-of-bounds memory (computed in u64 so
//! `addr + offset` cannot wrap), bad `call_indirect`, call-depth limit, and a FUEL counter that stops infinite loops.
//! Shift counts are taken modulo the width, rotates likewise; `rem_s(MIN, -1)` is 0, not a trap.
//!
//! COMMON USES: running untrusted plugins in a sandbox (Envoy/proxy filters, database UDFs, editors), edge and
//! serverless runtimes, blockchain VMs that meter execution with fuel/gas, language targets (Rust, C, Go) in
//! browsers, and teaching VM design: validation up front is what lets the interpreter skip per-op type checks.
//! Real engines: wasmtime (Cranelift JIT) and wasmi/wasm3 (interpreters).
//! Read: WebAssembly Core Specification https://webassembly.github.io/spec/core/   wasmtime https://github.com/bytecodealliance/wasmtime

// Read the modules in pipeline order: types and reader (the basics), module (what a decoded module is), decoder and
// validator (untrusted bytes to a checked module), instance and exec (run it), and assembler (build modules for the
// tests). Each stage uses only the stages before it, except that instance and exec are two halves of one
// `impl Instance`: instantiation runs the start function through the interpreter loop.
mod assembler; // Asm + ModuleBuilder: write modules from code
mod decoder; // bytes -> Module, every failure an Error with its offset
mod exec; // the interpreter loop and integer arithmetic
mod instance; // instantiate a module; call an export
mod module; // the decoded module and the opcode tables
mod reader; // the byte reader with LEB128 integers
mod types; // errors, value types, traps, values
mod validator; // the operand-stack type check

pub mod checks;
pub mod corpus;

pub use decoder::decode;
pub use instance::Instance;
pub use module::Module;
pub use types::{Error, Trap, Value};
pub use validator::validate;

/// Locals in one function (declared plus parameters). A body may declare billions with one LEB128 count.
pub const MAX_LOCALS: u64 = 10_000;
/// Bytes in one wasm memory page (fixed by the spec).
pub const PAGE: usize = 65536;
/// This interpreter's own cap on memory pages (4 MiB), so a hostile module cannot exhaust memory.
pub const MAX_PAGES: u32 = 64;
/// Nested calls before the call stack is "exhausted" (a trap, not a Rust stack overflow).
pub const MAX_DEPTH: u32 = 200;
