//! RECIPE 813 (compilers): algebraic effects and handlers, three ways: CPS with delimited continuations, a free monad, and a stack machine.
//! LEVEL: advanced
//! Use in: language runtimes and libraries that need user-defined control flow: exceptions, generators, async, backtracking, dependency injection.   Run: cargo run --release -p cb-algebraic-effects-handlers
//! COMMON USES: OCaml 5 effect handlers (the base of its schedulers; its continuations are one-shot), the Eff and Koka research languages,
//! and, as a restricted relative, Rust's `async`/`.await` (a function that can suspend and be resumed once by an executor).
//! Course: Plotkin and Pretnar, "Handlers of algebraic effects"; Dybvig, Peyton Jones and Sabry, "A monadic framework for delimited continuations".
//!
//! THE IDEA. `(perform op v)` says WHAT is wanted and nothing about how. `(handle body (return x e) (op p k e') ...)` gives the meaning:
//! when `body` performs `op`, the clause runs with the argument `p` and the continuation `k`: the rest of `body` UP TO this handler (a
//! DELIMITED continuation). The clause may ignore `k` (exceptions), call it once (state, generators, async) or many times
//! (nondeterminism). Handlers here are DEEP: calling `k` puts the same handler back around the resumed code. An op the handler does not
//! mention passes through to the next one out.
//! THREE IMPLEMENTATIONS of that one definition, compared on 500 random programs (result, printed output and errors):
//!  (a) CPS + METACONTINUATION. The continuation `k` is a Rust closure that runs "to the end of the current handler"; a separate linked list
//!      holds one frame per handler with the continuation outside it. `perform` cuts that list at the handling frame; resuming pushes the
//!      cut piece onto the caller's list. Everything is trampolined.
//!  (b) FREE MONAD, in direct Rust. Evaluation returns a DATA description: `Pure(v)` or `Op(name, arg, rest)`. `bind` appends to `rest`;
//!      a handler is a fold over this tree. Shortest to write. It recurses on the host stack, and each `perform` is re-wrapped by every
//!      enclosing `bind`, so deeply left-nested code is quadratic.
//!  (c) STACK MACHINE. The continuation is an explicit `Vec<Frame>`. A handler is a marker frame; `perform` splits the vector at the marker and
//!      the cut-off segment IS the continuation. Multi-shot: copy the segment on each resume. ONE-SHOT mode moves it instead and rejects a
//!      second resume. The machine also reports an op nobody handles to the HOST as a suspension that Rust code can keep, copy and resume.
//! WHAT RUST CAN AND CANNOT DO (last section). An `async fn` is compiled to a state machine, and `.await` is a suspension point; the executor
//! is a handler that resumes it. A future is one-shot: it is polled through `Pin<&mut Self>`, resumes by mutating itself, and in general is
//! not `Clone`, so you cannot run "the rest of the function" twice. Nondeterminism by resuming twice is therefore not expressible with
//! `.await`. The yield point is also fixed in the type: only the executor that polls the future "handles" it.
//!
//! Read: Plotkin and Pretnar (2009, title only); Dybvig, Peyton Jones and Sabry (2007, title only); Pretnar, "An introduction to algebraic
//! effects and handlers" (title only); OCaml manual https://ocaml.org/manual/effects.html ; Eff https://www.eff-lang.org/ ; Koka
//! https://koka-lang.github.io/koka/doc/index.html ; https://en.wikipedia.org/wiki/Delimited_continuation
//! TRY NEXT:
//!   - [S] Make the handlers SHALLOW in machine (c) (do not keep the marker in the captured segment); rewrite the state handler to match.
//!   - [S] Run the nondeterminism demo in one-shot mode and explain the error.
//!   - [M] In the free monad, count how often `bind` re-wraps an `Op` for `(+ (+ (+ (perform a 0) 1) 1) 1)`, then fix it with a queue of continuations.
//!   - [M] Represent the machine's stack as a persistent linked list so multi-shot capture copies nothing; measure `frames copied`.
//!   - [A] Project: add `finally` clauses that run exactly once even when a handler never resumes the continuation.

// Read the modules in this order: syntax (the language) and value (what the three implementations share), then the
// three implementations of one definition: cps (a), free (b) and machine (c). Then checks, which runs them side by side.
mod cps; // (a) CPS with a metacontinuation, trampolined
mod free; // (b) the free monad: a computation as data, a handler as a fold
mod machine; // (c) the stack machine: the continuation is a slice of an explicit stack
mod syntax; // the language: reader, parser and printer
mod value; // values, environments, primitives, the World and Obs

pub mod checks;

pub use cps::run as run_cps;
pub use free::run as run_free;
pub use machine::{Stats, run_with as run_machine};
pub use syntax::{Clause, E, Handler, Name, Op, T, parse, show};
pub use value::Obs;

/// The stack the checks run on (reserved, not used up front): the free monad recurses on the host stack, once per
/// `bind` around a `perform`, so deep random programs need far more than the default.
pub const CHECK_STACK: usize = 512 << 20;

/// Runs `f` on a thread with [`CHECK_STACK`] bytes of stack and returns what it returns. A panic in `f` (a failed
/// check) is passed on to the caller.
pub fn on_check_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let h = std::thread::Builder::new()
        .stack_size(CHECK_STACK)
        .spawn(f)
        .expect("spawn");
    match h.join() {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
