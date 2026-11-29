# cb-wasm-binary-interpreter

A small WebAssembly engine for the MVP subset, with i32 and i64 values. It takes untrusted bytes through the same
pipeline a real engine runs: decode, validate, instantiate, execute. A tiny assembler builds the test modules, and two
of them are also written out byte by byte to check the assembler.

This was once a single 3,000-line example file. It is now a crate, with one module for each stage, so you can read
one stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
pipeline, the design choices and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-wasm-binary-interpreter   # run every check, then time fib(27)
cargo test --release -p cb-wasm-binary-interpreter  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/types.rs` | The shared types: the decode `Error` with its offset, value types, `Trap` and `Value`. |
| `src/reader.rs` | The byte reader, with LEB128 integers that are capped by width and checked lengths. |
| `src/module.rs` | What a decoded module is: instructions, functions, globals, and the opcode tables. |
| `src/decoder.rs` | Decode: bytes to a `Module`, section by section. Blocks store the index of their `end`. |
| `src/validator.rs` | Validate: the spec's operand-stack type check, with a polymorphic stack after `unreachable`. |
| `src/instance.rs` | Instantiate: memory, globals, table, segments, the start function, and `call_export`. |
| `src/exec.rs` | Execute: the interpreter loop, branches, traps, fuel, and the integer arithmetic. |
| `src/assembler.rs` | `Asm` and `ModuleBuilder`: write modules from code, for the tests. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/modules.rs` | The test modules: factorial, gcd, two fibs, traps, memory and a table. |
| `src/corpus/random_expr.rs` | Random expression trees, with an emitter and a Rust oracle. |
| `src/checks/programs.rs` | LEB128, programs against Rust, traps, memory and tables. |
| `src/checks/validation.rs` | Ill-typed modules that must be rejected, and decode errors with offsets. |
| `src/checks/random.rs` | The differential test and the fuzzer. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a host program would. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages before it. The one exception is `instance.rs` and
`exec.rs`. They are two halves of one `impl Instance`. Instantiation runs the start function, so it calls the
interpreter loop, and the loop works on the instance's stacks.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass, with counts: 640 program runs, 17
rejected modules, 3,000 random expressions, 20,000 fuzz inputs. So the binary has to run the checks, and the tests
have to run the same ones. Both can only reach the library, so `src/checks/` lives there and both call it. Each check
returns what it counted, and the binary prints it.

## What is public

Most of the crate is `pub(crate)`. A stage is visible to the other stages, but not to the outside world. The public
API is what a host program needs:

- `decode` turns bytes into a `Module`, or an `Error` with `offset()` and `message()`.
- `validate` type-checks a `Module`.
- `Instance::new` instantiates it, `call_export` calls a function with `Value`s and returns values or a `Trap`.
  `set_budget` and `fuel_left` meter the call.
- `checks` and `corpus::modules` are what the binary and the tests need.

The module's fields stay private. A host never needs to reach into a decoded module, and keeping them private means
the engine can change its layout without breaking callers.
