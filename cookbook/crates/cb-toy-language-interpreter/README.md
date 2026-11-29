# cb-toy-language-interpreter

A small Lox-style scripting language with two back ends: a tree-walking interpreter and a bytecode VM. Both run the
same syntax tree, so each one tests the other.

This was once a single 3,800-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what the
language has, the pipeline, the limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-toy-language-interpreter   # run every check, then show three sample scripts
cargo test --release -p cb-toy-language-interpreter  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/errors.rs` | Spans, compile-time diagnostics with a caret line, and the run-time error with its stack trace. |
| `src/lexer.rs` | Scan: source text to tokens. Nested `/* */` comments; a bad character is a diagnostic, not a stop. |
| `src/ast.rs` | The syntax tree both back ends run. |
| `src/parser.rs` | Parse: recursive descent for statements, Pratt binding powers for operators, panic-mode recovery. |
| `src/resolver.rs` | Resolve: how many scopes up each variable lives, semantic errors, unused-local warnings. |
| `src/value.rs` | Run-time values and objects (scopes, functions, classes, VM closures), and the arithmetic and printing both back ends share. |
| `src/natives.rs` | `print`, `len`, `str` and the other built-in functions. |
| `src/interp.rs` | Back end A: the tree-walking interpreter. |
| `src/bytecode.rs` | Back end B: the instruction set and the compiled function (`Proto`). |
| `src/compiler.rs` | Back end B: the syntax tree to bytecode, with upvalues for captured variables. |
| `src/vm.rs` | Back end B: the stack VM. |
| `src/driver.rs` | Joins the stages: source to an `Outcome` on either back end. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/cases.rs` | The hand-written programs, each with its exact output or exact error. |
| `src/corpus/generator.rs` | A seeded generator of random programs for the differential test. |
| `src/checks.rs` | The checks. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages before it. The one exception is `value.rs` and
`bytecode.rs`, which use each other, because a compiled function's constants are values and a VM closure is a value
that holds a compiled function.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks.rs` lives there and both call it.

The checks run on a thread with a 512 MB stack (`on_interpreter_stack`). That memory is reserved, not used up front.
The deepest program the parser accepts, run at the deepest call depth, has to fit in that stack.

## What is public

Most of the crate is `pub(crate)`. A stage is visible to the other stages, but not to the outside world. The public
API is small:

- `run_source`, `Backend` and `Outcome` run a script.
- `diagnose` and `Diag` give you the front end's errors and warnings.
- `checks`, `corpus` and the limit constants are what the binary and the tests need.
