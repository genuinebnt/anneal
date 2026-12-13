# cb-algebraic-effects-handlers

Algebraic effects and handlers, built three ways. `(perform op v)` says what a program wants. A handler around it
says what that means: it gets the argument and the rest of the computation (the continuation), and it may drop it
(an exception), call it once (state, generators, async) or call it twice (backtracking). One small language, three
implementations, and checks that they always agree.

This was once a single 1,600-line example file. It is now a crate, with one module for each part, so you can read one
implementation at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the idea, the three implementations, what Rust's `async` can and cannot do, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-algebraic-effects-handlers   # run every demo and check
cargo test --release -p cb-algebraic-effects-handlers  # the same checks, one test each, plus unit tests
```

## Reading order

Read the language and the shared values first. Then the three implementations, in any order; each uses only
`syntax` and `value`.

| File | Part |
|---|---|
| `src/syntax.rs` | The language as s-expressions: `perform`, `handle` and the usual `let`, `if`, `match`, functions, lists. |
| `src/value.rs` | Values, environments, primitives, and `World` and `Obs`: the output and everything observable about a run. |
| `src/cps.rs` | (a) CPS with a metacontinuation: closures for the continuation, a list of handler frames, a trampoline. |
| `src/free.rs` | (b) The free monad: a computation is data (`Pure` or `Op`), a handler is a fold over it. |
| `src/machine.rs` | (c) The stack machine: the continuation is a slice of an explicit stack; one-shot and multi-shot. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, a seeded RNG, and `run_all`, which runs all three and insists they agree. |
| `src/checks/handlers.rs` | Handlers written in the language: exceptions, state, generators, choice, a scheduler, handler order, one-shot. |
| `src/checks/host.rs` | The host as the outermost handler: a resumable parser, and the scheduler again with Rust futures. |
| `src/checks/random.rs` | A generator of random, well-scoped programs. |
| `src/checks/agreement.rs` | 500 random programs on all three implementations, and the four state laws. |
| `tests/checks.rs` | One test for each demo and check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every demo and check. So the binary has to run them, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The checks print
their part of the report as before; `cargo test` hides that output unless a test fails.

The binary passes one RNG from check to check, so the tests replay the checks before theirs to see the same cases.
Everything runs on a thread with a 512 MB stack (`on_check_stack`), reserved, not used up front, because the free
monad recurses on the host stack.

## What is public

- `parse`, `show` and the syntax types (`E`, `T`, `Handler`, `Clause`, `Op`, `Name`) write a program.
- `run_cps`, `run_free` and `run_machine` run it on each implementation. Each returns an `Obs`: the result, the
  printed lines and the number of performs. `run_machine` also returns `Stats` (captures, frames copied).
- `checks`, `on_check_stack` and `CHECK_STACK`, for the binary and the tests.

Everything else is `pub(crate)` or private: values, environments, continuations and the machine itself never leave
the crate.
