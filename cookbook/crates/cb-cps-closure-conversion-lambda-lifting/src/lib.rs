//! RECIPE 814 (compilers): ANF, CPS (Plotkin and one-pass), defunctionalisation, closure conversion, lambda lifting and trampolines.
//! LEVEL: advanced
//! Use in: the middle end of any compiler for a language with first-class functions, and any place you must turn recursion or callbacks into data.   Run: cargo run --release -p cb-cps-closure-conversion-lambda-lifting
//! COMMON USES: CPS and ANF as compiler intermediate forms (SML/NJ is built around CPS; GHC's Core-to-STG pipeline works on an ANF-like form),
//! closure conversion in every native compiler with lambdas (rustc turns a closure into an anonymous struct holding its captures),
//! lambda lifting in lazy-language compilers, defunctionalisation to make continuations serialisable (workflow engines, explicit-stack interpreters).
//! Course: Reynolds, "Definitional interpreters for higher-order programming languages"; Danvy and Filinski, "Representing control".
//!
//! THE PIPELINE. One small strict language (ints, n-ary lambdas, `let`, `letrec`, `if`: non-zero is true) and one transformation per
//! section, each with its own machine, so that the meaning can be re-checked after every step.
//!  0. UNIQUIFY: give every binder a different name. Later passes MOVE code under other binders; without this step they capture variables
//!     (demonstrated below: the one-pass CPS transform returns a wrong number on a shadowing program).
//!  1. A-NORMAL FORM: every argument of a call, operator and `if` is atomic; every intermediate result has a name. Evaluation order is
//!     now written in the program.
//!  2. CPS: no function returns. Each takes an extra argument `k`, "what to do with the result", and every call is a TAIL CALL. So the machine
//!     for CPS is a loop without a stack: the stack has become the chain of continuation closures.
//!     PLOTKIN's transform is three lines per case but litters the output with "administrative" redexes `(fn (k) ...) k2`.
//!     DANVY-FILINSKI's one-pass transform represents the continuation at COMPILE time as a Rust closure, which is applied during the
//!     translation instead of being emitted. Result: exactly the redexes of the source program, none added (asserted).
//!     (A source redex may be hidden behind a `let` in function position; see `source_redexes`.)
//!  3. CLOSURE CONVERSION: every lambda becomes closed top-level code plus a FLAT closure record of the free variables it captures.
//!  4. LAMBDA LIFTING (Johnsson): the other way to remove free variables: add them as extra PARAMETERS. A `letrec` function that is only
//!     called needs no allocation at all (`Direct` call); used as a value it becomes a partial application. If f calls g, f must also receive
//!     g's extra parameters (transitively), which closure conversion avoids by passing g's record.
//!  5. DEFUNCTIONALISATION (Reynolds): replace "a function value" by a constructor of a data type, one per lambda, and "call it" by one
//!     `apply` that dispatches on the constructor. Applied AFTER CPS, the continuation constructors are exactly the stack frames of an
//!     abstract machine. Because they are plain data, a running computation can be written to text, read back and resumed (done below).
//!  6. TAIL CALLS: a call in tail position needs no stack frame. The TRAMPOLINE returns such a call as a value to a driver loop.
//! LIMITS. Machines use `Rc` environments; freeing a very long continuation chain recurses inside `Drop`, so `main` runs on a large stack.
//! The "depth" numbers count the evaluator's own recursion, which is what a native stack would hold.
//!
//! Read: Reynolds (1972, title only); Plotkin, "Call-by-name, call-by-value and the lambda-calculus" (1975, title only); Danvy and Filinski (1992,
//! title only); Flanagan et al., "The essence of compiling with continuations" (1993, title only); Johnsson, "Lambda lifting" (1985, title only);
//! Appel, "Compiling with Continuations" (book, title only); https://en.wikipedia.org/wiki/Continuation-passing_style ;
//! https://en.wikipedia.org/wiki/A-normal_form ; https://en.wikipedia.org/wiki/Defunctionalization ; https://en.wikipedia.org/wiki/Lambda_lifting
//! TRY NEXT:
//!   - [S] In `all_stages`, give `lift_program` the source instead of the uniquified program and find a random program on which it fails.
//!   - [S] Change `cps_tail` so a tail call wraps the continuation as `(fn (x) (k x))`; watch the continuation chain grow in the loop demo.
//!   - [M] Add an eta-reduction pass over CPS output and measure the size change.
//!   - [M] Make closure conversion share one environment record between sibling lambdas ("linked closures") and discuss what it keeps alive.
//!   - [A] Project: emit C from the closure-converted form (one C function per code block) and compile it.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: lang and parser (the language), names (free variables, stage 0), eval (the
// reference machine and the trampoline), then one module per stage: anf, cps, closure, lift, defun. Then checks,
// which runs every stage on the same programs and compares the results.
mod anf; // 1: A-normal form
mod closure; // 3: closure conversion, and its machine
mod cps; // 2: CPS, Plotkin and one-pass, and its stackless machine
mod defun; // 5: defunctionalised CPS, saved and resumed
mod eval; // the reference interpreter and the trampoline
mod lang; // the language, builders, printer
mod lift; // 4: lambda lifting, and its machine
mod names; // free variables and 0: uniquify
mod parser; // s-expressions to terms

pub mod checks;
