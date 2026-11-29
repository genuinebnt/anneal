//! CAPSTONE 16 (compilers): a Lox-style scripting language: scanner, Pratt/recursive-descent parser, resolver, tree-walk interpreter AND a bytecode VM, differentially tested.
//! LEVEL: capstone
//! Use in: embedded scripting, config/rule languages, learning how interpreters and compilers are layered.   Run: cargo run --release -p cb-toy-language-interpreter
//!
//! WHAT: a small dynamically typed language in the style of Crafting Interpreters' "Lox" (jlox + clox): numbers, strings, booleans, nil,
//!   lists (via natives), variables, blocks, `if`/`while`/`for`/`break`/`continue`, first-class functions with closures, classes with
//!   methods, `init`, `this`, single inheritance and `super`. Natives: print, len, str, num, type, assert, list, push, get, set, pop.
//! WHY: every interpreter is the same pipeline; writing both a tree-walker and a bytecode VM for ONE AST lets us test each against the other.
//! PIPELINE (each stage is a plain function, tested alone and together):
//!   scan      source -> tokens with spans (strings with escapes, `//` and NESTED `/* */` comments); lexical errors are diagnostics, scanning continues
//!   parse     recursive descent for statements, Pratt (binding powers) for binary operators; PANIC-MODE recovery: on an error we record it,
//!             skip to the next statement boundary (`;` or a statement keyword) and go on, so one run reports many syntax errors with line:col + caret
//!   resolve   a static pass over the AST: computes for every variable use how many scopes up it lives (so closures capture the RIGHT variable,
//!             not whatever shadows it later), and reports use-before-define in an own initialiser, duplicate locals, `return` outside a function,
//!             `this`/`super` outside a class, `break` outside a loop; unused locals become WARNINGS
//!   run       back end A: tree-walking interpreter over environments (Rc<Env> chains), call stack of names+lines for traces, call-depth limit
//!             (Stack overflow.), step FUEL limit (so a runaway script is an error, not a hang)
//!             back end B: compile the same AST to bytecode (a Vec<Op> per function) and run it on a stack VM with clox-style UPVALUES
//!             (open upvalues point into the stack and are closed, i.e. copied to the heap, when their variable goes out of scope);
//!             the VM covers everything except classes (compile reports "unsupported" and the differential test skips those programs)
//! `for` is desugared to `while` (+ an increment slot so `continue` still runs it). Division by zero is a runtime error (not inf) so both
//!   back ends agree. Rc cycles (closure <-> environment) are never collected: acceptable for short-lived scripts, a real VM would use a GC.
//! LIMITS: source nesting, reported diagnostics, one string, one list, printed output and live objects are each capped (see the
//!   constants below). They are not a total memory budget, native work (comparing or printing) costs one fuel step however big,
//!   and the interpreter expects the 512 MB (reserved, not used up front) thread that `main` starts.
//! VERIFICATION: a hand-written suite with exact expected output (fib, closures, higher-order functions, sieve, sorts, JSON printer, classes,
//!   mutual recursion, the loop-closure capture rule) and exact error messages + stack traces; then 300 seeded random programs run on BOTH back
//!   ends must produce identical output and identical errors. Timing of tree-walk vs bytecode on fib(27) is printed (not asserted).
//! COMMON USES: game/engine scripting, configuration DSLs, rule engines, formula languages, teaching compilers; the same stages appear in
//!   CPython/Lua/V8 (bytecode + upvalues), TypeScript/rustc (scanner -> parser -> resolver/semantic analysis -> back end) and linters (resolver warnings).
//! Read: Crafting Interpreters https://craftinginterpreters.com/ (parts II and III), Matklad on Pratt parsing
//!   https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html , the Lua 5 VM paper https://www.lua.org/doc/jucs05.pdf

// Read the modules in pipeline order: errors, lexer, ast, parser and resolver (the front end both back ends share), then
// value and natives (what a running script works with), interp (back end A), bytecode, compiler and vm (back end B), and
// driver, which joins the stages. Each stage is a plain function over the previous stage's output.
mod ast; // the tree both back ends run
mod bytecode; // back end B: the instruction set
mod compiler; // back end B: AST -> bytecode
mod driver; // source -> outcome on either back end
mod errors; // spans, compile-time diagnostics and the run-time error with its trace
mod interp; // back end A: the tree-walking interpreter
mod lexer; // scan: source -> tokens
mod natives; // print, len, str, ... : one table for both back ends
mod parser; // parse: tokens -> AST, with panic-mode recovery
mod resolver; // resolve: scope depths, semantic errors, warnings
mod value; // run-time values and the arithmetic both back ends share
mod vm; // back end B: the stack VM with upvalues

pub mod checks;
pub mod corpus;

pub use driver::{Backend, Outcome, diagnose, run_source};
pub use errors::Diag;

pub const MAX_CALL_DEPTH: usize = 400;
pub const DEFAULT_FUEL: u64 = 20_000_000_000;
// Bounds on what a script or its source may ask for. They cap one thing each; together they are not a memory budget.
/// Parser levels, so every later recursive walk of the tree is bounded too.
pub const MAX_NESTING: usize = 200;
/// Each diagnostic costs one pass over the source to find its line and column.
pub const MAX_DIAGS: usize = 100;
/// Bytes in one string, made by `+` or by turning a value into text.
pub const MAX_TEXT: usize = 1 << 20;
/// Items in one list.
pub const MAX_LIST: usize = 100_000;
/// Bytes printed by one run.
pub const MAX_OUTPUT: usize = 1 << 22;
/// Lists, functions, classes and instances alive at once: bounds how deep a value chain gets.
pub const MAX_LIVE: usize = 100_000;
/// The stack the interpreter expects (reserved, not used up front): tree-walking recursion uses several Rust frames
/// per script call, and the deepest accepted tree at the deepest call depth must fit.
pub const INTERPRETER_STACK: usize = 512 * 1024 * 1024;

/// Runs `f` on a thread with [`INTERPRETER_STACK`] bytes of stack and returns what it returns. A panic in `f` (a failed
/// check) is passed on to the caller.
pub fn on_interpreter_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let h = std::thread::Builder::new()
        .stack_size(INTERPRETER_STACK)
        .spawn(f)
        .expect("spawn interpreter thread");
    match h.join() {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
